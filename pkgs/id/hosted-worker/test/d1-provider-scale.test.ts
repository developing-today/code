import assert from "node:assert/strict";
import test from "node:test";
import { CloudflareD1Provider, parseRetryAfterMs } from "../src/d1-provider.ts";
import { ProviderError } from "../src/tenant-ops.ts";

const ACCOUNT_ID = "0123456789abcdef0123456789abcdef";

test("parseRetryAfterMs handles delta seconds, HTTP-date, and invalid headers", () => {
  const now = Date.UTC(2026, 11, 23, 1, 50, 0);
  assert.equal(parseRetryAfterMs("12", now), 12_000);
  assert.equal(parseRetryAfterMs("Wed, 23 Dec 2026 01:50:30 GMT", now), 30_000);
  assert.equal(parseRetryAfterMs("Wed, 23 Dec 2026 01:49:00 GMT", now), 0);
  assert.equal(parseRetryAfterMs("", now), null);
  assert.equal(parseRetryAfterMs("not-a-date", now), null);
});

test("CloudflareD1Provider records Retry-After and retryable failure stats on 429", async () => {
  const provider = new CloudflareD1Provider({
    accountId: ACCOUNT_ID,
    apiToken: "secret-token-never-logged",
    fetch: async () =>
      new Response(JSON.stringify({ success: false }), {
        status: 429,
        headers: { "retry-after": "7" },
      }),
  });
  await assert.rejects(
    () => provider.findDatabase("tenant-db:abc123"),
    (err: unknown) => err instanceof ProviderError && err.retryable === true,
  );
  const stats = provider.getStats();
  assert.equal(stats.calls, 1);
  assert.equal(stats.retryableFailures, 1);
  assert.equal(stats.lastRetryAfterMs, 7_000);
});

test("CloudflareD1Provider paginates findDatabase across result_info.total_pages", async () => {
  const urls: string[] = [];
  const provider = new CloudflareD1Provider({
    accountId: ACCOUNT_ID,
    apiToken: "secret-token-never-logged",
    maxLookupPages: 3,
    fetch: async (url) => {
      urls.push(url);
      if (urls.length === 1) {
        return new Response(
          JSON.stringify({
            success: true,
            result: [{ uuid: "other-uuid", name: "id-tenant-abc123-extra" }],
            result_info: { page: 1, total_pages: 2 },
          }),
          { status: 200 },
        );
      }
      return new Response(
        JSON.stringify({
          success: true,
          result: [{ uuid: "exact-uuid", name: "id-tenant-abc123" }],
          result_info: { page: 2, total_pages: 2 },
        }),
        { status: 200 },
      );
    },
  });
  const handle = await provider.findDatabase("tenant-db:abc123");
  assert.deepEqual(handle, { dbId: "exact-uuid" });
  assert.equal(urls.length, 2);
  assert.equal(provider.getStats().succeeded, 2);
});
