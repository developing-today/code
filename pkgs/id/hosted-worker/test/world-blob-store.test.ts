import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { FailClosed, type R2BucketLike } from "../src/routing.ts";
import { WorldBlobStore, type WorldBlobActor } from "../src/world-blob-store.ts";

const ACTOR: WorldBlobActor = { bindingId: "0123456789abcdef0123456789abcdef" };
const T0 = "2026-01-01T00:00:00.000Z";

class Bucket implements R2BucketLike {
  objects = new Map<string, Uint8Array>();
  calls: string[] = [];
  async head(key: string) {
    this.calls.push(`head:${key}`);
    const value = this.objects.get(key);
    return value ? { size: value.length } : null;
  }
  async get(key: string) {
    this.calls.push(`get:${key}`);
    const value = this.objects.get(key);
    return value ? { size: value.length, body: new Blob([value]).stream() } : null;
  }
  async put(key: string, value: ArrayBuffer | Uint8Array) {
    this.calls.push(`put:${key}`);
    this.objects.set(key, new Uint8Array(value instanceof ArrayBuffer ? value : value.slice()));
  }
  async delete(key: string) {
    this.calls.push(`delete:${key}`);
    this.objects.delete(key);
  }
  async list({ prefix }: { prefix: string }) {
    this.calls.push(`list:${prefix}`);
    return {
      objects: [...this.objects.keys()].filter((key) => key.startsWith(prefix)).map((key) => ({ key })),
      truncated: false,
    };
  }
}

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function makeStore(name: string, bucket: Bucket, authorize = async () => true) {
  const sql = fakeSql();
  const store = new WorldBlobStore({
    sql,
    world: { jurisdiction: "us", name },
    env: { WORLD_BLOBS_US: bucket },
    authorize,
  });
  return { db: sql.db, store };
}

test("world blob writes deduplicate within a world and isolate identical bytes across worlds", async () => {
  const bucket = new Bucket();
  const alpha = makeStore("alpha", bucket);
  const beta = makeStore("beta", bucket);
  const bytes = new TextEncoder().encode("same world content");

  const a1 = await alpha.store.put(bytes, ACTOR, { now: T0 });
  const a2 = await alpha.store.put(bytes, ACTOR, { now: T0 });
  const b1 = await beta.store.put(bytes, ACTOR, { now: T0 });

  assert.equal(a1.contentId, a2.contentId);
  assert.equal(a1.referenceId, a2.referenceId);
  assert.equal(a2.created, false);
  assert.equal(b1.contentId, a1.contentId);
  assert.notEqual(b1.referenceId, a1.referenceId);
  assert.deepEqual([...bucket.objects.keys()].sort(), [
    `worlds/us/alpha/${a1.contentId}`,
    `worlds/us/beta/${a1.contentId}`,
  ]);
  assert.deepEqual(await alpha.store.read(a1.contentId, ACTOR), bytes);
  assert.deepEqual(await beta.store.read(a1.contentId, ACTOR), bytes);
  alpha.db.close();
  beta.db.close();
});

test("world blob authorization is checked before bucket reads and writes", async () => {
  const bucket = new Bucket();
  const { db, store } = makeStore("alpha", bucket, async () => false);
  await assert.rejects(
    () => store.put(new TextEncoder().encode("secret"), ACTOR),
    (error: unknown) => error instanceof FailClosed && error.code === "world_blob_forbidden",
  );
  assert.deepEqual(bucket.calls, []);
  db.close();
});

test("world blob reads reauthorize the owner and stay in the selected jurisdiction bucket", async () => {
  const usBucket = new Bucket();
  const euBucket = new Bucket();
  const env = { WORLD_BLOBS_US: usBucket, WORLD_BLOBS_EU: euBucket };
  const usSql = fakeSql();
  let usMembershipLive = true;
  const authorizeUs = async (actor: WorldBlobActor | null, world: { jurisdiction: string | null; name: string }) =>
    usMembershipLive && actor?.bindingId === ACTOR.bindingId && world.jurisdiction === "us" && world.name === "alpha";
  const usStore = new WorldBlobStore({
    sql: usSql,
    world: { jurisdiction: "us", name: "alpha" },
    env,
    authorize: authorizeUs,
  });
  const bytes = new TextEncoder().encode("partition-local world content");
  const written = await usStore.put(bytes, ACTOR, { now: T0 });
  const usCallsBeforeDeniedRead = usBucket.calls.slice();

  // Oracle: a revoked world participant is refused before the R2 read, even
  // when a live world-owned reference exists for the same content id.
  usMembershipLive = false;
  await assert.rejects(
    () => usStore.read(written.contentId, ACTOR),
    (error: unknown) => error instanceof FailClosed && error.code === "world_blob_forbidden",
  );
  assert.deepEqual(usBucket.calls, usCallsBeforeDeniedRead);

  // The same digest in another jurisdiction must use its configured bucket;
  // the US bucket is not a fallback source for an EU-owned reference.
  const euSql = fakeSql();
  const euStore = new WorldBlobStore({
    sql: euSql,
    world: { jurisdiction: "eu", name: "alpha" },
    env,
    authorize: async (actor, world) =>
      actor?.bindingId === ACTOR.bindingId && world.jurisdiction === "eu" && world.name === "alpha",
  });
  const euCallsBeforeForeignReference = euBucket.calls.slice();
  await assert.rejects(
    () => euStore.read(written.contentId, ACTOR),
    (error: unknown) => error instanceof FailClosed && error.code === "world_blob_not_found",
  );
  assert.deepEqual(euBucket.calls, euCallsBeforeForeignReference);
  const euWritten = await euStore.put(bytes, ACTOR, { now: T0 });
  assert.equal(euWritten.contentId, written.contentId);
  const usCallsBeforeEuRead = usBucket.calls.slice();
  assert.deepEqual(await euStore.read(euWritten.contentId, ACTOR), bytes);
  assert.deepEqual(usBucket.calls, usCallsBeforeEuRead);
  assert.deepEqual([...usBucket.objects.keys()], [`worlds/us/alpha/${written.contentId}`]);
  assert.deepEqual([...euBucket.objects.keys()], [`worlds/eu/alpha/${euWritten.contentId}`]);
  usSql.db.close();
  euSql.db.close();
});

test("world blob GC waits through grace, rechecks references, and deletes only the world key", async () => {
  const bucket = new Bucket();
  const alpha = makeStore("alpha", bucket);
  const beta = makeStore("beta", bucket);
  const bytes = new TextEncoder().encode("shared digest, distinct world objects");
  const a = await alpha.store.put(bytes, ACTOR, { now: T0 });
  const b = await beta.store.put(bytes, ACTOR, { now: T0 });

  await alpha.store.remove(a.referenceId, ACTOR, { now: T0 });
  assert.deepEqual(await alpha.store.collect({ now: T0, graceMs: 1_000 }), { marked: 0, deleted: 0 });
  assert.deepEqual(await alpha.store.collect({ now: "2026-01-01T00:00:00.500Z", graceMs: 1_000 }), {
    marked: 0,
    deleted: 0,
  });
  assert.deepEqual(await alpha.store.collect({ now: "2026-01-01T00:00:01.000Z", graceMs: 1_000 }), {
    marked: 0,
    deleted: 1,
  });

  assert.equal(bucket.objects.has(`worlds/us/alpha/${a.contentId}`), false);
  assert.equal(bucket.objects.has(`worlds/us/beta/${b.contentId}`), true);
  assert.deepEqual(await beta.store.read(b.contentId, ACTOR), bytes);
  alpha.db.close();
  beta.db.close();
});

test("world blob GC discovers and grace-fences an object left without a reference", async () => {
  const bucket = new Bucket();
  const { db, store } = makeStore("alpha", bucket);
  const bytes = new TextEncoder().encode("orphaned after interrupted reference write");
  const contentId = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
  await bucket.put(`worlds/us/alpha/${contentId}`, bytes);

  assert.deepEqual(await store.collect({ now: T0, graceMs: 1_000 }), { marked: 1, deleted: 0 });
  assert.deepEqual(await store.collect({ now: "2026-01-01T00:00:01.000Z", graceMs: 1_000 }), { marked: 0, deleted: 1 });
  assert.equal(bucket.objects.has(`worlds/us/alpha/${contentId}`), false);
  db.close();
});

test("world blob GC refuses to run without its trusted maintenance authorization", async () => {
  const bucket = new Bucket();
  const { db, store } = makeStore("alpha", bucket, async (_actor, _world, operation) => operation !== "gc");
  await assert.rejects(
    () => store.collect({ now: T0 }),
    (error: unknown) => error instanceof FailClosed && error.code === "world_blob_forbidden",
  );
  assert.deepEqual(bucket.calls, []);
  db.close();
});

test("idempotent world blob put skips redundant bucket upload when replica is present and self-heals when absent", async () => {
  const bucket = new Bucket();
  const { db, store } = makeStore("alpha", bucket);
  const bytes = new TextEncoder().encode("deduplicated payload");

  const first = await store.put(bytes, ACTOR, { now: T0 });
  const key = `worlds/us/alpha/${first.contentId}`;
  assert.equal(bucket.calls.filter((c) => c === `put:${key}`).length, 1);

  const second = await store.put(bytes, ACTOR, { now: T0 });
  assert.equal(second.created, false);
  assert.equal(second.referenceId, first.referenceId);
  assert.equal(
    bucket.calls.filter((c) => c === `put:${key}`).length,
    1,
    "second put should use head instead of re-uploading",
  );
  assert.equal(bucket.calls.filter((c) => c === `head:${key}`).length, 1);

  // If the replica vanished out-of-band, a repeated put heals it.
  bucket.objects.delete(key);
  const healed = await store.put(bytes, ACTOR, { now: T0 });
  assert.equal(healed.created, false);
  assert.equal(bucket.calls.filter((c) => c === `put:${key}`).length, 2);
  assert.deepEqual(await store.read(first.contentId, ACTOR), bytes);
  db.close();
});

test("world blob GC batches SQL lookups and avoids candidate deletes for live objects", async () => {
  const bucket = new Bucket();
  const sql = fakeSql();
  const queries: string[] = [];
  const countedSql = {
    exec(query: string, ...params: unknown[]) {
      queries.push(query.trim());
      return sql.exec(query, ...params);
    },
  };
  const store = new WorldBlobStore({
    sql: countedSql,
    world: { jurisdiction: "us", name: "alpha" },
    env: { WORLD_BLOBS_US: bucket },
    authorize: async () => true,
  });
  for (let i = 0; i < 5; i++) {
    await store.put(new TextEncoder().encode(`live-blob-${i}`), ACTOR, { now: T0 });
  }
  queries.length = 0;

  assert.deepEqual(await store.collect({ now: T0, graceMs: 1_000 }), { marked: 0, deleted: 0 });
  assert.equal(queries.length, 2, "collect should run only the two batched SELECT queries when all blobs are live");
  assert.equal(
    queries.some((q) => /^DELETE/i.test(q)),
    false,
    "live blobs without candidate rows must not trigger DELETE writes",
  );
  sql.db.close();
});
