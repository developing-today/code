// Run with the built id-store helper. Each phase tears down its native
// process completely, then opens the same redb file through a new host.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { nativePublicCache } from "../graph/native-ordered-cache.mjs";
import { orderedCache } from "../graph/ordered-reads.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { capacity, expectations, probe } from "./ordered-read-fixture.mjs";

async function setup(t, bytes) {
  const dir = await mkdtemp(join(tmpdir(), "graph-read-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  return async (job, budget = bytes) => {
    const cache = nativePublicCache({ executable: process.env.ID_ORDERED_CACHE,
      path: join(dir, "host.redb"), bytes: budget, scope: "anonymous-v1" });
    try {
      return await job(cache, orderedCache(cache, "anonymous-v1", "public"));
    } finally {
      assert.equal(await cache.close(), 0);
    }
  };
}

test("same ordered read matrix after each native host exits", async t => {
  const run = await setup(t, 256 * 1024);
  for (const [phase, expected] of Object.entries(expectations)) {
    assert.deepEqual(await run(cache => probe(cache, phase), capacity(phase)), expected, phase);
  }
});

test("native public pins survive pressure and restart until explicit removal", async t => {
  const run = await setup(t, 1200);
  const bytes = new TextEncoder().encode("drawing");
  const file = { kind: "file", format: "text", label: "A", size: bytes.length, hash: digest(bytes), sources: [] };
  const object = descriptor(file);
  const first = new Uint8Array(320).fill(3), second = new Uint8Array(320).fill(4);
  await run(async (cache, shared) => {
    await shared.set(object, { file });
    await assert.rejects(cache.keep([object, file.hash]), /missing/);
    await shared.set(file.hash, new Uint8Array(bytes.length));
    await assert.rejects(cache.keep([object, file.hash]), /invalid/);
    await shared.set(file.hash, bytes);
    await cache.keep([object, file.hash]);
    await shared.set(digest(first), first);
    await assert.rejects(shared.set(file.hash, first), /kept/);
    await assert.rejects(shared.set(file.hash, null), /kept/);
    const foreign = orderedCache(cache, "anonymous-v2", "public");
    assert.equal(await foreign.get(object), undefined);
    assert.throws(() => foreign.set(object, { file }), /invalid/);
    assert.throws(() => orderedCache(cache, "anonymous-v1", "private").set(file.hash, bytes), /invalid/);
  });
  await run(async (cache, shared) => {
    const large = new Uint8Array(950);
    await assert.rejects(shared.set(digest(large), large), /quota/);
    assert.deepEqual(await shared.get(digest(first)), first);
    assert.equal(await shared.set(digest(second), second), 1);
    assert.equal(await shared.get(digest(first)), undefined);
    assert.deepEqual(await shared.get(file.hash), bytes);
    assert.deepEqual(await shared.get(object), { file });
    await cache.remove(object);
    await cache.remove(file.hash);
    assert.equal(await shared.set(digest(large), large), 1);
  });
  await run(async (_, shared) => {
    assert.equal(await shared.get(file.hash), undefined);
    assert.equal(await shared.get(object), undefined);
    assert.deepEqual(await shared.get(digest(new Uint8Array(950))), new Uint8Array(950));
  });
});

test("a keep requires the actual content and byte count of every file", async t => {
  const run = await setup(t, 4096);
  const bytes = new TextEncoder().encode("drawing");
  const file = { kind: "file", format: "text", label: "A", size: bytes.length, hash: digest(bytes), sources: [] };
  const object = descriptor(file);
  await run(async (cache, shared) => {
    await shared.set(object, { file });
    await shared.set(file.hash, bytes);
    for (const invalid of [{ ...file, size: 0 }, { ...file, hash: object }]) {
      const key = descriptor(invalid);
      await shared.set(key, { file: invalid });
      await assert.rejects(cache.keep([file.hash, object, key]), /invalid/);
    }
    await shared.set(file.hash, null);
    await shared.set(object, null);
  });
});
