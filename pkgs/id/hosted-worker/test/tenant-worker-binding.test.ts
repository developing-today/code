// Oracle: Cloudflare's documented WFP multipart upload contract and #20353's
// invariant: exactly the persisted tenant's D1 and jurisdiction blob binding;
// a management acknowledgement is an upload receipt, never activation proof.
import { test } from "node:test";
import assert from "node:assert/strict";
import { CloudflareTenantWorkerUploader, tenantWorkerUploaderFromEnv } from "../src/tenant-worker-upload.ts";
import { tenantWorkerBindings, tenantWorkerScriptName } from "../src/tenant-worker-binding.ts";

const DATABASES = ["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"];
const TENANTS = ["a".repeat(32), "b".repeat(32)];
const ACCOUNT = "c".repeat(32);
const TOKEN = "test-management-secret";
const MODULE = "export class UserDO {} export default { fetch() { return new Response('unready', {status:503}); } };";

function config(fetchFn: (input: string, init?: RequestInit) => Promise<Response>) {
  return {
    accountId: ACCOUNT,
    apiToken: TOKEN,
    dispatchNamespace: "id-tenants",
    module: MODULE,
    blobBuckets: { us: "tenant-blobs-us", eu: "tenant-blobs-eu" },
    fetch: fetchFn,
  };
}

async function metadata(init?: RequestInit) {
  assert.ok(init?.body instanceof FormData);
  const part = init.body.get("metadata");
  assert.ok(part instanceof Blob);
  return JSON.parse(await part.text());
}

test("two tenants upload isolated multipart bindings; deterministic retries retain the SQLite namespace", async () => {
  const calls: Array<{ url: string; meta: unknown }> = [];
  const uploader = new CloudflareTenantWorkerUploader(
    config(async (url, init) => {
      assert.equal(init?.method, "PUT");
      assert.equal(init?.redirect, "error");
      assert.deepEqual(init?.headers, { authorization: `Bearer ${TOKEN}` });
      const meta = await metadata(init);
      const code = (init!.body as FormData).get("tenant.js");
      assert.ok(code instanceof Blob);
      assert.equal(code.type, "application/javascript+module");
      assert.equal(await code.text(), MODULE);
      assert.equal(meta.main_module, "tenant.js");
      assert.deepEqual(meta.exports, { UserDO: { type: "durable-object", storage: "sqlite" } });
      assert.equal(JSON.stringify(meta).includes(TOKEN), false, "no account credential enters tenant bindings");
      assert.equal(JSON.stringify(meta).includes("activated"), false);
      calls.push({ url, meta });
      return Response.json({ success: true, result: { id: url.split("/").at(-1) } });
    }),
  );
  for (let index = 0; index < DATABASES.length; index++) {
    const databaseId = DATABASES[index];
    const jurisdiction = index === 0 ? "us" : "eu";
    const intent = { tenantId: TENANTS[index], databaseId, jurisdiction } as const;
    const receipt = await uploader.upload(intent);
    assert.deepEqual(receipt, {
      ...intent,
      scriptName: tenantWorkerScriptName(databaseId),
      moduleDigest: receipt.moduleDigest,
    });
    assert.match(receipt.moduleDigest, /^[0-9a-f]{64}$/);
    assert.equal("activated" in receipt, false);
    assert.deepEqual(
      (calls.at(-1)!.meta as { bindings: unknown }).bindings,
      tenantWorkerBindings(databaseId, jurisdiction, `tenant-blobs-${jurisdiction}`),
    );
    const previous = calls.at(-1);
    assert.deepEqual(await uploader.upload(intent), receipt);
    assert.deepEqual(calls.at(-1), previous, "same destination, module and declarative namespace on retry");
  }
  assert.notEqual(calls[0].url, calls[2].url);
  assert.equal(JSON.stringify(calls[0]).includes(DATABASES[1]), false);
  assert.equal(JSON.stringify(calls[2]).includes(DATABASES[0]), false);
});

test("HTTP failure, false/missing envelope, wrong script and lost response produce no receipt", async () => {
  for (const answer of [
    new Response("provider diagnostic", { status: 429 }),
    Response.json({ success: false, result: { id: tenantWorkerScriptName(DATABASES[0]) } }),
    Response.json({ success: true }),
    Response.json({ success: true, result: { id: tenantWorkerScriptName(DATABASES[1]) } }),
    new Response("not json"),
  ]) {
    const uploader = new CloudflareTenantWorkerUploader(config(async () => answer));
    await assert.rejects(
      uploader.upload({ tenantId: TENANTS[0], databaseId: DATABASES[0], jurisdiction: "us" }),
      (e: unknown) => e instanceof Error && !e.message.includes(TOKEN) && !e.message.includes("provider diagnostic"),
    );
  }
  let attempts = 0;
  const uploader = new CloudflareTenantWorkerUploader(
    config(async (url) => {
      if (++attempts === 1) throw new Error(TOKEN);
      return Response.json({ success: true, result: { id: url.split("/").at(-1) } });
    }),
  );
  const intent = { tenantId: TENANTS[0], databaseId: DATABASES[0], jurisdiction: "us" } as const;
  await assert.rejects(uploader.upload(intent), /could not reach/);
  assert.equal((await uploader.upload(intent)).databaseId, DATABASES[0], "a lost response is retryable");
});

test("invalid identity and absent jurisdiction bucket refuse before the account API", async () => {
  let calls = 0;
  const uploader = new CloudflareTenantWorkerUploader(
    config(async () => {
      calls++;
      throw new Error("must not call");
    }),
  );
  for (const intent of [
    { tenantId: "not-a-binding", databaseId: DATABASES[0], jurisdiction: "us" },
    { tenantId: TENANTS[0], databaseId: "invalid-d1", jurisdiction: "us" },
    { tenantId: TENANTS[0], databaseId: DATABASES[0], jurisdiction: "fedramp" },
    { tenantId: TENANTS[0], databaseId: DATABASES[0], jurisdiction: "elsewhere" },
  ])
    await assert.rejects(uploader.upload(intent as never));
  assert.equal(calls, 0);
  assert.equal(tenantWorkerUploaderFromEnv({}), null);
  assert.throws(
    () =>
      tenantWorkerUploaderFromEnv({
        WFP_PROVISIONING_ACCOUNT_ID: ACCOUNT,
        WFP_PROVISIONING_API_TOKEN: TOKEN,
        TENANT_WORKER_DISPATCH_NAMESPACE: "id-tenants",
        TENANT_WORKER_MODULE: MODULE,
        TENANT_WORKER_BLOB_BUCKETS: "not-json",
      }),
    /misconfigured/,
  );
});

test("tenantWorkerBindings normalizes UUID/bucket whitespace and rejects invalid bucket names or prototype jurisdictions", () => {
  const upperId = DATABASES[0].toUpperCase();
  const bindings = tenantWorkerBindings(upperId, "us", "  tenant-blobs-us  ");
  assert.equal(bindings[0].database_id, DATABASES[0]);
  assert.equal(bindings[1].text, DATABASES[0]);
  assert.equal(bindings[3].bucket_name, "tenant-blobs-us");

  for (const badBucket of [
    "",
    "   ",
    "UPPER-BUCKET",
    "bad bucket",
    "-leading-hyphen",
    "ab",
    null as unknown as string,
  ]) {
    assert.throws(() => tenantWorkerBindings(DATABASES[0], "us", badBucket), /blob bucket binding/);
  }
  for (const badJurisdiction of ["toString", "constructor", "__proto__"]) {
    assert.throws(
      () => tenantWorkerBindings(DATABASES[0], badJurisdiction as never, "tenant-blobs-us"),
      /blob bucket binding/,
    );
  }
  assert.throws(() => tenantWorkerScriptName(null as unknown as string), /Cloudflare D1 database id/);
});
