import assert from "node:assert/strict";
import test from "node:test";
import {
  CLOUDFLARE_API_BASE,
  CloudflareD1Provider,
  TENANT_D1_NAME_PREFIX,
  cloudflareD1ProviderFromEnv,
  parseRetryAfterMs,
  tenantDatabaseName,
} from "../src/d1-provider.ts";
import { ProviderError } from "../src/tenant-ops.ts";

const ACCOUNT_ID = "0123456789abcdef0123456789abcdef";

test("CloudflareD1Provider constructor and env builder fail closed on invalid config", () => {
  assert.throws(() => new CloudflareD1Provider({ accountId: "short", apiToken: "tok" }), Error);
  assert.throws(() => new CloudflareD1Provider({ accountId: ACCOUNT_ID, apiToken: "   " }), Error);
  assert.throws(() => new CloudflareD1Provider({ accountId: ACCOUNT_ID, apiToken: "bad\rtoken" }), Error);
  assert.throws(() => new CloudflareD1Provider({ accountId: ACCOUNT_ID, apiToken: "tok", timeoutMs: 0 }), RangeError);
  assert.throws(
    () => new CloudflareD1Provider({ accountId: ACCOUNT_ID, apiToken: "tok", maxLookupPages: 0 }),
    RangeError,
  );
  assert.throws(
    () => new CloudflareD1Provider({ accountId: ACCOUNT_ID, apiToken: "tok", maxLookupPages: 21 }),
    RangeError,
  );

  assert.equal(cloudflareD1ProviderFromEnv({}), null);
  assert.equal(
    cloudflareD1ProviderFromEnv({ D1_PROVISIONING_ACCOUNT_ID: "bad", D1_PROVISIONING_API_TOKEN: "tok" }),
    null,
  );
  assert.equal(
    cloudflareD1ProviderFromEnv({ D1_PROVISIONING_ACCOUNT_ID: ACCOUNT_ID, D1_PROVISIONING_API_TOKEN: "a\nb" }),
    null,
  );
  assert.ok(
    cloudflareD1ProviderFromEnv({
      D1_PROVISIONING_ACCOUNT_ID: ACCOUNT_ID,
      D1_PROVISIONING_API_TOKEN: "valid-tok",
    }) instanceof CloudflareD1Provider,
  );
  assert.equal(CLOUDFLARE_API_BASE, "https://api.cloudflare.com/client/v4");
});

test("tenantDatabaseName maps valid request IDs deterministically and rejects malformed IDs", () => {
  assert.equal(tenantDatabaseName("tenant-db:abc123"), `${TENANT_D1_NAME_PREFIX}abc123`);
  for (const bad of ["", "other:abc", "tenant-db:", "tenant-db:UPPER", "tenant-db:has-dash"]) {
    assert.throws(
      () => tenantDatabaseName(bad),
      (err: unknown) => err instanceof ProviderError && err.retryable === false,
    );
  }
  assert.equal(parseRetryAfterMs(null, 1000), null);
  assert.equal(parseRetryAfterMs("0", 1000), 0);
});

test("findDatabase ignores non-object entries, respects maxLookupPages cap, and rejects duplicate exact names", async () => {
  let pagesFetched = 0;
  const capped = new CloudflareD1Provider({
    accountId: ACCOUNT_ID,
    apiToken: "secret-tok",
    maxLookupPages: 2,
    fetch: async () => {
      pagesFetched++;
      return new Response(
        JSON.stringify({
          success: true,
          result: [null, "junk", [], { uuid: "other", name: "id-tenant-abc123-suffix" }],
          result_info: { page: pagesFetched, total_pages: 5 },
        }),
        { status: 200 },
      );
    },
  });
  const missing = await capped.findDatabase("tenant-db:abc123");
  assert.equal(missing, null);
  assert.equal(pagesFetched, 2);

  const duplicate = new CloudflareD1Provider({
    accountId: ACCOUNT_ID,
    apiToken: "secret-tok",
    fetch: async () =>
      new Response(
        JSON.stringify({
          success: true,
          result: [
            { uuid: "uuid-1", name: "id-tenant-dup1" },
            { uuid: "uuid-2", name: "id-tenant-dup1" },
          ],
          result_info: { page: 1, total_pages: 1 },
        }),
        { status: 200 },
      ),
  });
  await assert.rejects(
    () => duplicate.findDatabase("tenant-db:dup1"),
    (err: unknown) => err instanceof ProviderError && err.retryable === false,
  );
});

test("dropDatabase treats 404 as idempotent without permanent failure, and resetStats clears counters", async () => {
  let statusToReturn = 404;
  const provider = new CloudflareD1Provider({
    accountId: ACCOUNT_ID,
    apiToken: "secret-tok",
    fetch: async () => new Response(JSON.stringify({ success: false }), { status: statusToReturn }),
  });

  await provider.dropDatabase("12345678-1234-1234-1234-123456789abc");
  assert.equal(provider.getStats().calls, 1);
  assert.equal(provider.getStats().permanentFailures, 0);
  assert.equal(provider.getStats().retryableFailures, 0);

  await assert.rejects(
    () => provider.dropDatabase("not valid id!"),
    (err: unknown) => err instanceof ProviderError && err.retryable === false,
  );

  statusToReturn = 400;
  await assert.rejects(
    () =>
      provider.createDatabase({
        requestId: "tenant-db:req1",
        tenantId: "t1",
        jurisdiction: "us",
        backend: "d1",
      }),
    (err: unknown) => err instanceof ProviderError && err.retryable === false,
  );
  assert.equal(provider.getStats().permanentFailures, 1);

  await assert.rejects(
    () =>
      provider.createDatabase({
        requestId: "tenant-db:req1",
        tenantId: "t1",
        jurisdiction: "us",
        backend: "turso",
      }),
    (err: unknown) => err instanceof ProviderError && err.retryable === false,
  );

  provider.resetStats();
  assert.deepEqual(provider.getStats(), {
    calls: 0,
    succeeded: 0,
    retryableFailures: 0,
    permanentFailures: 0,
    timeouts: 0,
    lastRetryAfterMs: null,
    totalLatencyMs: 0,
  });
});
