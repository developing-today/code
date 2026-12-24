// Slice A of #3811 (#9954): blob round-trip via reference
// indirection and user isolation, proven against the real UserDO
// class with an in-memory SQLite (node:sqlite) behind its SQL
// interface and an in-memory bucket behind the R2 interface. The
// workerd-level proof (real R2 emulation) lives in smoke/smoke.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { UserDO, HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "../src/user-do.ts";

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
  return {
    objects,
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
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function makeDO(name: string, bucket: ReturnType<typeof fakeBucket>, jurisdiction = "us") {
  const state = {
    id: { name },
    storage: { sql: fakeSql() },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  const env =
    jurisdiction === "eu"
      ? { BLOBS_EU: bucket }
      : jurisdiction === "fedramp"
        ? { BLOBS_FEDRAMP: bucket }
        : { BLOBS_US: bucket };
  return new UserDO(state as never, env as never);
}

function routed(path: string, binding: string, init: RequestInit = {}, jurisdiction = "us"): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, binding);
  headers.set(HDR_JURISDICTION, jurisdiction);
  headers.set(HDR_ROUTED, "restricted");
  return new Request("https://do" + path, { ...init, headers });
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const d = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

test("blob round-trip via reference indirection", async () => {
  const bucket = fakeBucket();
  const doA = makeDO(A, bucket);
  const bytes = new TextEncoder().encode("hello hosted world");
  const put = await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }));
  assert.equal(put.status, 200);
  const putBody = (await put.json()) as { hash: string; size: number; deduped: boolean };
  assert.equal(putBody.hash, await sha256Hex(bytes));
  assert.equal(putBody.size, bytes.byteLength);
  assert.equal(putBody.deduped, false);
  assert.equal(bucket.objects.size, 1);

  const get = await doA.fetch(routed("/v1/blobs/" + putBody.hash, A));
  assert.equal(get.status, 200);
  assert.equal(get.headers.get("cache-control"), "private, no-store");
  assert.equal(get.headers.get("x-content-type-options"), "nosniff");
  assert.equal(get.headers.get("referrer-policy"), "no-referrer");
  assert.equal(get.headers.get("x-blob-size"), String(bytes.byteLength));
  assert.deepEqual(new Uint8Array(await get.arrayBuffer()), bytes);
});

test("user B cannot read user A's blob by hash; dedup grants B its own reference", async () => {
  const bucket = fakeBucket();
  const doA = makeDO(A, bucket);
  const doB = makeDO(B, bucket);
  const bytes = new TextEncoder().encode("shared content");
  const put = await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }));
  const { hash } = (await put.json()) as { hash: string };

  const stolen = await doB.fetch(routed("/v1/blobs/" + hash, B));
  assert.equal(stolen.status, 404, "B has no reference row, so A's blob is invisible by hash");
  assert.equal(stolen.headers.get("cache-control"), "private, no-store");
  assert.equal(stolen.headers.get("x-content-type-options"), "nosniff");
  assert.equal(stolen.headers.get("referrer-policy"), "no-referrer");

  const putB = await doB.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }));
  const putBBody = (await putB.json()) as { hash: string; deduped: boolean };
  assert.equal(putBBody.hash, hash);
  assert.equal(putBBody.deduped, false, "deduped is tenant-local so B cannot probe A's plaintext blob existence");
  assert.equal(bucket.objects.size, 1, "identical bytes are still stored once in R2");
  const getB = await doB.fetch(routed("/v1/blobs/" + hash, B));
  assert.equal(getB.status, 200, "B's own reference makes the blob readable for B");
  const putB2 = await doB.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }));
  assert.equal(
    ((await putB2.json()) as { deduped: boolean }).deduped,
    true,
    "B's own repeat upload reports deduped=true",
  );
});

test("delete removes only the caller's reference; shared bytes survive", async () => {
  const bucket = fakeBucket();
  const doA = makeDO(A, bucket);
  const doB = makeDO(B, bucket);
  const bytes = new TextEncoder().encode("delete me not");
  const { hash } = (await (await doA.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }))).json()) as {
    hash: string;
  };
  await doB.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }));

  const del = await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }));
  assert.equal(del.status, 200);
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A))).status, 404);
  assert.equal((await doB.fetch(routed("/v1/blobs/" + hash, B))).status, 200, "B's read is unaffected by A's delete");
  assert.equal(bucket.objects.size, 1, "byte reclamation is GC's job, not delete's");
  assert.equal((await doA.fetch(routed("/v1/blobs/" + hash, A, { method: "DELETE" }))).status, 404);
});

test("blob routes stay behind the identity guard; schema is v3", async () => {
  const bucket = fakeBucket();
  const doA = makeDO(A, bucket);
  const unrouted = new Request("https://do/v1/blobs", { method: "PUT", body: "x" });
  assert.equal((await doA.fetch(unrouted)).status, 403);
  const unroutedGet = await doA.fetch(new Request("https://do/v1/blobs/" + "a".repeat(64)));
  assert.equal(unroutedGet.status, 403);
  assert.equal(unroutedGet.headers.get("cache-control"), "private, no-store");
  assert.equal(unroutedGet.headers.get("x-content-type-options"), "nosniff");
  assert.equal(unroutedGet.headers.get("referrer-policy"), "no-referrer");
  const state = await doA.fetch(routed("/v1/state", A));
  const body = (await state.json()) as { schema_version: number };
  assert.equal(body.schema_version, 3);
  const badHash = await doA.fetch(routed("/v1/blobs/not-a-hash", A));
  assert.equal(badHash.status, 404);
  assert.equal(badHash.headers.get("cache-control"), "private, no-store");
  assert.equal(badHash.headers.get("x-content-type-options"), "nosniff");
  assert.equal(badHash.headers.get("referrer-policy"), "no-referrer");
});

test("blobs are jurisdiction-local: same bytes in us and eu land in different buckets", async () => {
  const usBucket = fakeBucket();
  const euBucket = fakeBucket();
  const doUS = makeDO(A, usBucket, "us");
  const doEU = makeDO(B, euBucket, "eu");
  const bytes = new TextEncoder().encode("same bytes both jurisdictions");
  const putUS = await doUS.fetch(routed("/v1/blobs", A, { method: "PUT", body: bytes }, "us"));
  assert.equal(putUS.status, 200);
  const putEU = await doEU.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }, "eu"));
  assert.equal(putEU.status, 200);
  const { hash } = (await putUS.json()) as { hash: string };
  assert.equal(((await putEU.json()) as { hash: string }).hash, hash, "content hash is stable across jurisdictions");
  assert.equal(usBucket.objects.size, 1);
  assert.equal(euBucket.objects.size, 1, "eu bytes land in the eu bucket, not the us bucket");
});

test("missing jurisdiction bucket binding fails closed", async () => {
  const bucket = fakeBucket();
  // Env wires only the us bucket; an eu request must fail closed, not fall back.
  const doEU = makeDO(B, bucket, "us");
  const bytes = new TextEncoder().encode("eu without eu bucket");
  const put = await doEU.fetch(routed("/v1/blobs", B, { method: "PUT", body: bytes }, "eu"));
  assert.equal(put.status, 503);
  assert.equal(((await put.json()) as { error: string }).error, "blobs_unavailable");
});
