import assert from "node:assert/strict";
import { test } from "node:test";
import {
  CloudflareTenantWorkerUploader,
  tenantWorkerUploaderFromEnv,
  uploadTenantWorkerBatch,
  type TenantWorkerUploadIntent,
} from "../src/tenant-worker-upload.ts";
import { FailClosed } from "../src/routing.ts";
import { tenantWorkerScriptName } from "../src/tenant-worker-binding.ts";

const ACCOUNT_ID = "a".repeat(32);
const DB_ID_1 = "11111111-2222-3333-4444-555555555555";
const DB_ID_2 = "22222222-2222-3333-4444-555555555555";
const DB_ID_3 = "33333333-2222-3333-4444-555555555555";
// A tenant id is a minted binding id: 32 lowercase hex characters.
const TENANT_1 = "1".repeat(32);
const TENANT_2 = "2".repeat(32);
const TENANT_3 = "3".repeat(32);

function okUploadFetch(): (input: string, init?: RequestInit) => Promise<Response> {
  return async (input) => {
    const scriptName = input.split("/").pop() ?? "";
    return new Response(JSON.stringify({ success: true, result: { id: scriptName } }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  };
}

test("CloudflareTenantWorkerUploader validates config, copies buckets defensively, and caches moduleDigest", async () => {
  assert.throws(
    () =>
      new CloudflareTenantWorkerUploader({
        accountId: "bad-account",
        apiToken: "tok",
        dispatchNamespace: "ns",
        module: "export class UserDO {}",
        blobBuckets: { us: "id-blobs-us" },
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_unavailable",
  );
  assert.throws(
    () =>
      new CloudflareTenantWorkerUploader({
        accountId: ACCOUNT_ID,
        apiToken: "tok",
        dispatchNamespace: "ns",
        module: "export class UserDO {}",
        blobBuckets: { us: "id-blobs-us" },
        timeoutMs: 0,
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_unavailable",
  );

  const buckets = { us: "id-blobs-us" };
  const uploader = new CloudflareTenantWorkerUploader({
    accountId: ACCOUNT_ID,
    apiToken: "secret-token",
    dispatchNamespace: "id-tenants",
    module: "export class UserDO {}",
    blobBuckets: buckets,
    fetch: okUploadFetch(),
  });

  // Mutating caller's bucket map after construction must not affect uploader
  buckets.us = "invalid bucket!";
  assert.equal(uploader.hasBucketFor("us"), true);
  assert.equal(uploader.hasBucketFor("eu"), false);
  assert.ok(uploader.moduleByteLength() > 0);

  const [d1, d2, d3] = await Promise.all([uploader.moduleDigest(), uploader.moduleDigest(), uploader.moduleDigest()]);
  assert.equal(d1, d2);
  assert.equal(d2, d3);
  assert.match(d1, /^[0-9a-f]{64}$/);
  assert.equal(uploader.stats().digestCacheMisses, 1);
  assert.equal(uploader.stats().digestCacheHits, 2);

  // resetStats zeroes counters without discarding the cached digest
  uploader.resetStats();
  await uploader.moduleDigest();
  assert.equal(uploader.stats().digestCacheMisses, 0);
  assert.equal(uploader.stats().digestCacheHits, 1);
});

test("CloudflareTenantWorkerUploader tracks pre-aborted signals, timeouts, and mismatched envelopes", async () => {
  let fetchCalls = 0;
  const uploader = new CloudflareTenantWorkerUploader({
    accountId: ACCOUNT_ID,
    apiToken: "secret-token",
    dispatchNamespace: "id-tenants",
    module: "export class UserDO {}",
    blobBuckets: { us: "id-blobs-us" },
    fetch: async (_url, init) => {
      fetchCalls += 1;
      if (fetchCalls === 1) {
        return await new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
        });
      }
      return new Response(JSON.stringify({ success: true, result: { id: "wrong-script" } }), { status: 200 });
    },
  });

  const intent: TenantWorkerUploadIntent = {
    tenantId: TENANT_1,
    databaseId: DB_ID_1,
    jurisdiction: "us",
  };

  // Pre-aborted signal short-circuits without calling fetch
  const ac = new AbortController();
  ac.abort();
  await assert.rejects(
    () => uploader.upload(intent, { signal: ac.signal }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_aborted",
  );
  assert.equal(fetchCalls, 0);

  // Per-upload timeout increments uploadsTimedOut
  await assert.rejects(
    () => uploader.upload(intent, { timeoutMs: 15 }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_timeout",
  );

  // 2xx envelope with mismatched result.id fails closed and increments uploadsFailed
  await assert.rejects(
    () => uploader.upload(intent),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_failed",
  );

  const stats = uploader.stats();
  assert.equal(stats.uploadsAttempted, 3);
  assert.equal(stats.uploadsAborted, 1);
  assert.equal(stats.uploadsTimedOut, 1);
  assert.equal(stats.uploadsFailed, 1);
  assert.equal(stats.uploadsSucceeded, 0);
});

test("uploadTenantWorkerBatch bounds concurrency, isolates failures, and preserves order", async () => {
  let active = 0;
  let peak = 0;
  const uploader = new CloudflareTenantWorkerUploader({
    accountId: ACCOUNT_ID,
    apiToken: "secret-token",
    dispatchNamespace: "id-tenants",
    module: "export class UserDO {}",
    blobBuckets: { us: "id-blobs-us" },
    fetch: async (input) => {
      active += 1;
      if (active > peak) peak = active;
      await new Promise((r) => setTimeout(r, 10));
      active -= 1;
      const scriptName = input.split("/").pop() ?? "";
      if (scriptName === tenantWorkerScriptName(DB_ID_2)) {
        return new Response(JSON.stringify({ success: false }), { status: 500 });
      }
      return new Response(JSON.stringify({ success: true, result: { id: scriptName } }), { status: 200 });
    },
  });

  const empty = await uploadTenantWorkerBatch(uploader, [], 4);
  assert.deepEqual(empty, { succeeded: [], failed: [] });

  const intents: TenantWorkerUploadIntent[] = [
    { tenantId: TENANT_1, databaseId: DB_ID_1, jurisdiction: "us" },
    { tenantId: TENANT_2, databaseId: DB_ID_2, jurisdiction: "us" },
    { tenantId: TENANT_3, databaseId: DB_ID_3, jurisdiction: "us" },
  ];

  const batch = await uploadTenantWorkerBatch(uploader, intents, 2);
  assert.ok(peak <= 2);
  assert.deepEqual(
    batch.succeeded.map((r) => r.tenantId),
    [TENANT_1, TENANT_3],
  );
  assert.deepEqual(
    batch.failed.map((f) => f.intent.tenantId),
    [TENANT_2],
  );
  assert.equal(tenantWorkerUploaderFromEnv({}), null);
  assert.throws(
    () =>
      tenantWorkerUploaderFromEnv({
        WFP_PROVISIONING_ACCOUNT_ID: ACCOUNT_ID,
        WFP_PROVISIONING_API_TOKEN: "tok",
        TENANT_WORKER_DISPATCH_NAMESPACE: "ns",
        TENANT_WORKER_MODULE: "export class UserDO {}",
        TENANT_WORKER_BLOB_BUCKETS: "[]",
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_unavailable",
  );
});
