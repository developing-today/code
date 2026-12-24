// Memoized digest, timeout/abort resilience, and telemetry tests for tenant-worker-upload.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import { CloudflareTenantWorkerUploader } from "../src/tenant-worker-upload.ts";

const ACCOUNT = "c".repeat(32);
const TOKEN = "test-management-secret";
const TENANT = "a".repeat(32);
const DB_ID = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const MODULE = "export class UserDO {} export default { fetch() { return new Response('unready', {status:503}); } };";

function makeUploader(
  fetchFn: (input: string, init?: RequestInit) => Promise<Response>,
  timeoutMs?: number,
) {
  return new CloudflareTenantWorkerUploader({
    accountId: ACCOUNT,
    apiToken: TOKEN,
    dispatchNamespace: "id-tenants",
    module: MODULE,
    blobBuckets: { us: "tenant-blobs-us", eu: "tenant-blobs-eu" },
    fetch: fetchFn,
    ...(timeoutMs !== undefined ? { timeoutMs } : {}),
  });
}

test("moduleDigest is memoized across repeated uploads and tracked in stats", async () => {
  const uploader = makeUploader(async (url) =>
    Response.json({ success: true, result: { id: url.split("/").at(-1) } }),
  );
  const intent = { tenantId: TENANT, databaseId: DB_ID, jurisdiction: "us" as const };

  const r1 = await uploader.upload(intent);
  const r2 = await uploader.upload(intent);
  assert.equal(r1.moduleDigest, r2.moduleDigest);

  const stats = uploader.stats();
  assert.equal(stats.uploadsAttempted, 2);
  assert.equal(stats.uploadsSucceeded, 2);
  assert.equal(stats.uploadsFailed, 0);
  assert.equal(stats.digestCacheMisses, 1);
  assert.equal(stats.digestCacheHits, 1);
});

test("invalid timeoutMs fails closed and active timeout maps hung management API calls to tenant_worker_upload_timeout", async () => {
  assert.throws(
    () => makeUploader(async () => new Response(), 0),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_unavailable",
  );
  assert.throws(
    () => makeUploader(async () => new Response(), -10),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_unavailable",
  );

  const uploader = makeUploader(async (_url, init) => {
    return await new Promise<Response>((_resolve, reject) => {
      init?.signal?.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
    });
  }, 15);

  await assert.rejects(
    () => uploader.upload({ tenantId: TENANT, databaseId: DB_ID, jurisdiction: "us" }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_timeout",
  );
  assert.equal(uploader.stats().uploadsTimedOut, 1);
});

test("external AbortSignal aborts cleanly before hitting fetch", async () => {
  let fetchCalls = 0;
  const uploader = makeUploader(async () => {
    fetchCalls++;
    return new Response();
  });
  const controller = new AbortController();
  controller.abort();

  await assert.rejects(
    () => uploader.upload({ tenantId: TENANT, databaseId: DB_ID, jurisdiction: "us" }, { signal: controller.signal }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_upload_aborted",
  );
  assert.equal(fetchCalls, 0);
  assert.equal(uploader.stats().uploadsAborted, 1);
});
