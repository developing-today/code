// #29536 slice 2: BlobHolderDO and its wiring into UserDO uploads and
// deletes. Real UserDO and BlobHolderDO classes over in-memory SQLite
// (node:sqlite) and a fake bucket, with a fake jurisdiction-restricted
// namespace, in the pattern of test/blobs.test.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BLOB_HOLDER_PATH, BlobHolderDO, HDR_BLOB_HOLDER, parseHolderName } from "../src/blob-holder-do.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, HOLDER_SYNC_PAGE, UserDO } from "../src/user-do.ts";
import { blobHolderStub, FailClosed } from "../src/routing.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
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

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  const puts: string[] = [];
  return {
    objects,
    puts,
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      if (!v) return null;
      return {
        size: v.byteLength,
        body: new ReadableStream({
          start(c) {
            c.enqueue(v);
            c.close();
          },
        }),
      };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      puts.push(key);
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function doState(name: string) {
  return {
    id: { name },
    storage: { sql: fakeSql() },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
}

/** A jurisdiction-restricted namespace that creates BlobHolderDO
 *  objects on demand and records every name it was asked for. */
function holderNamespace(bucket: ReturnType<typeof fakeBucket>, graceMs?: number) {
  const objects = new Map<string, BlobHolderDO>();
  const restricted: string[] = [];
  let down = false;
  const inner = {
    jurisdiction(j: string) {
      restricted.push(j);
      return inner;
    },
    idFromName(name: string) {
      return name;
    },
    get(id: unknown) {
      const name = String(id);
      if (!objects.has(name))
        objects.set(
          name,
          new BlobHolderDO(
            doState(name) as never,
            { BLOBS_US: bucket } as never,
            graceMs === undefined ? {} : { policy: { graceMs } },
          ),
        );
      return {
        fetch: (req: Request) => {
          if (down) return Promise.reject(new Error("holder object unreachable"));
          return (objects.get(name) as BlobHolderDO).fetch(req);
        },
      };
    },
  };
  return {
    ns: inner,
    objects,
    restricted,
    setDown(v: boolean) {
      down = v;
    },
  };
}

function makeUser(name: string, bucket: ReturnType<typeof fakeBucket>, holders?: ReturnType<typeof holderNamespace>) {
  return new UserDO(
    doState(name) as never,
    { BLOBS_US: bucket, ...(holders === undefined ? {} : { BLOB_HOLDERS: holders.ns }) } as never,
  );
}

function routed(path: string, binding: string, init: RequestInit = {}, cse = "0"): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, binding);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_CSE, cse);
  return new Request("https://do" + path, { ...init, headers });
}

function holderReq(route: string, body?: unknown, internal = true): Request {
  return new Request(`https://hosted.internal${BLOB_HOLDER_PATH}${route}`, {
    method: body === undefined ? "GET" : "POST",
    headers: internal ? { [HDR_BLOB_HOLDER]: "1", "content-type": "application/json" } : {},
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
}

async function shard(holders: ReturnType<typeof holderNamespace>, hash: string): Promise<BlobHolderDO> {
  const name = `us:${hash.slice(0, 2)}`;
  const obj = holders.objects.get(name);
  assert.ok(obj, `no holder object ${name}`);
  return obj;
}

test("holder names parse as <jurisdiction>:<two hex>", () => {
  assert.deepEqual(parseHolderName("us:ab"), { jurisdiction: "us", shard: "ab" });
  assert.deepEqual(parseHolderName("eu:00"), { jurisdiction: "eu", shard: "00" });
  for (const bad of ["us", "us:abc", "us:AB", "mars:ab", "", null, undefined]) assert.equal(parseHolderName(bad), null);
  assert.throws(() => blobHolderStub(holderNamespace(fakeBucket()).ns, "us", "zz"), FailClosed);
});

test("a plaintext upload admits its binding in the hash's shard; a delete releases it", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  const doA = makeUser(A, bucket, holders);
  const doB = makeUser(B, bucket, holders);
  const bytes = new TextEncoder().encode("shared plaintext");
  const put = (await (await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }))).json()) as {
    hash: string;
  };
  const hash = put.hash;
  await doB.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }));
  await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }));
  assert.deepEqual([...holders.objects.keys()], [`us:${hash.slice(0, 2)}`], "one shard object, by hash prefix");
  assert.ok(
    holders.restricted.every((j) => j === "us"),
    "always the restricted namespace of the blob's jurisdiction",
  );

  const holder = await shard(holders, hash);
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }))).status, 200);
  const releasedAgain = await holder.fetch(holderReq("release", { hash, binding: A }));
  assert.deepEqual(await releasedAgain.json(), { released: false }, "A's holder row was already released");
  const releasedB = await holder.fetch(holderReq("release", { hash, binding: B }));
  assert.deepEqual(await releasedB.json(), { released: true }, "B's holder row was admitted by B's upload");
  assert.ok(bucket.objects.has(hash), "nothing deletes bytes until a live sweep");
});

test("client-encrypted uploads never touch the holder ledger", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  const doA = makeUser(A, bucket, holders);
  const bytes = new TextEncoder().encode("ciphertext");
  await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }, "1"));
  assert.equal(holders.objects.size, 0);
});

test("an unreachable ledger fails the upload closed with no reference created", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  holders.setDown(true);
  const doA = makeUser(A, bucket, holders);
  const bytes = new TextEncoder().encode("needs a holder");
  const res = await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }));
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "blob_holder_unavailable");
  assert.equal(bucket.objects.size, 0, "no bytes were written");
  holders.setDown(false);
  const ok = (await (await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }))).json()) as {
    hash: string;
  };
  assert.equal((await doA.fetch(routed("/v1/blobs/" + ok.hash, A))).status, 200, "a retry succeeds");
});

test("an unreachable ledger does not fail a delete", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  const doA = makeUser(A, bucket, holders);
  const bytes = new TextEncoder().encode("delete while down");
  const { hash } = (await (await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }))).json()) as {
    hash: string;
  };
  holders.setDown(true);
  const del = await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }));
  assert.equal(del.status, 200);
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A))).status, 404);
});

test("an upload after a fenced delete skips the head and puts the bytes again", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket, 0);
  const doA = makeUser(A, bucket, holders);
  const doB = makeUser(B, bucket, holders);
  const bytes = new TextEncoder().encode("collected then re-uploaded");
  const { hash } = (await (await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }))).json()) as {
    hash: string;
  };
  const holder = await shard(holders, hash);
  await holder.fetch(holderReq("backfill", { epoch: "b1" }));
  await holder.fetch(holderReq("sweep", {}));
  await holder.fetch(holderReq("sweep", {}));
  assert.equal((await holder.fetch(holderReq("promote", {}))).status, 200);
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }))).status, 200);
  const swept = (await (await holder.fetch(holderReq("sweep", {}))).json()) as { deleted: string[] };
  assert.deepEqual(swept.deleted, [hash], "zero grace: the last release is collected on the next sweep");
  assert.ok(!bucket.objects.has(hash));

  // A stale object under the key (the fenced delete still in flight)
  // must not be trusted: the restage answer makes B put the bytes.
  bucket.objects.set(hash, new Uint8Array([0]));
  const before = bucket.puts.length;
  assert.equal((await doB.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }))).status, 200);
  assert.equal(bucket.puts.length, before + 1, "the head was skipped and the bytes written again");
  assert.deepEqual(bucket.objects.get(hash), bytes);
  assert.equal((await doB.fetch(routed("/v1/blobs/" + hash, B))).status, 200);
});

test("holder routes refuse requests without the internal header and unknown routes", async () => {
  const bucket = fakeBucket();
  const holder = new BlobHolderDO(doState("us:ab") as never, { BLOBS_US: bucket } as never);
  assert.equal((await holder.fetch(holderReq("state", undefined, false))).status, 404);
  assert.equal((await holder.fetch(holderReq("nope", {}))).status, 404);
  const bad = await holder.fetch(holderReq("admit", { hash: "cd" + "0".repeat(62), binding: A }));
  assert.equal(bad.status, 409, "another shard's hash");
  const unnamed = new BlobHolderDO(doState("garbage") as never, { BLOBS_US: bucket } as never);
  assert.equal((await unnamed.fetch(holderReq("state"))).status, 503);
  const promote = await holder.fetch(holderReq("promote", {}));
  assert.equal(promote.status, 409, "no backfill recorded yet");
});

function syncReq(binding: string, query = "", cse = "0", internal = true): Request {
  return routed(
    `/v1/blob-holders/sync${query}`,
    binding,
    { method: "POST", headers: internal ? { [HDR_BLOB_HOLDER]: "1" } : {} },
    cse,
  );
}

test("holder sync admits every plaintext hash a user holds, in pages", async () => {
  const bucket = fakeBucket();
  // Uploads happen before the ledger exists (no BLOB_HOLDERS binding).
  const sql = doState(A);
  const before = new UserDO(sql as never, { BLOBS_US: bucket } as never);
  const hashes: string[] = [];
  for (let i = 0; i < 3; i++) {
    const r = await before.fetch(
      routed("/v1/blobs", A, { method: "PUT", body: new TextEncoder().encode(`pre-ledger ${i}`) }),
    );
    hashes.push(((await r.json()) as { hash: string }).hash);
  }
  const holders = holderNamespace(bucket);
  const after = new UserDO(sql as never, { BLOBS_US: bucket, BLOB_HOLDERS: holders.ns } as never);
  const first = (await (await after.fetch(syncReq(A, "?limit=2"))).json()) as { admitted: number; next: string | null };
  assert.equal(first.admitted, 2);
  assert.ok(first.next !== null);
  const second = (await (await after.fetch(syncReq(A, `?after=${first.next}&limit=2`))).json()) as {
    admitted: number;
    next: string | null;
  };
  assert.equal(second.admitted, 1);
  assert.equal(second.next, null);
  for (const hash of hashes) {
    const holder = await shard(holders, hash);
    const res = await holder.fetch(holderReq("release", { hash, binding: A }));
    assert.deepEqual(await res.json(), { released: true }, `sync admitted ${hash}`);
  }
  assert.equal(HOLDER_SYNC_PAGE, 500);
  assert.equal((await after.fetch(syncReq(A, "?limit=501"))).status, 400);
  assert.equal((await after.fetch(syncReq(A, "?after=xyz"))).status, 400);
});

test("a release that failed on delete is retried by the next holder sync", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  const doA = makeUser(A, bucket, holders);
  const { hash } = (await (
    await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: new TextEncoder().encode("release later") }))
  ).json()) as { hash: string };
  holders.setDown(true);
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }))).status, 200);
  holders.setDown(false);
  const holder = await shard(holders, hash);
  const synced = (await (await doA.fetch(syncReq(A))).json()) as { released: number; admitted: number };
  assert.equal(synced.released, 1);
  assert.equal(synced.admitted, 0);
  const again = await holder.fetch(holderReq("release", { hash, binding: A }));
  assert.deepEqual(await again.json(), { released: false }, "the sync already released it");
  const twice = (await (await doA.fetch(syncReq(A))).json()) as { released: number };
  assert.equal(twice.released, 0, "the pending release is cleared once done");
});

test("holder sync needs the internal header and a bound namespace; CSE bindings have nothing to sync", async () => {
  const bucket = fakeBucket();
  const holders = holderNamespace(bucket);
  const doA = makeUser(A, bucket, holders);
  assert.equal((await doA.fetch(syncReq(A, "", "0", false))).status, 404);
  const unbound = makeUser(B, bucket);
  assert.equal((await unbound.fetch(syncReq(B))).status, 503);
  const cse = makeUser(B, bucket, holders);
  const res = (await (await cse.fetch(syncReq(B, "", "1"))).json()) as {
    client_side_encryption: boolean;
    admitted: number;
  };
  assert.equal(res.client_side_encryption, true);
  assert.equal(res.admitted, 0);
});
