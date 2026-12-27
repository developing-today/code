import assert from "node:assert/strict";
import test from "node:test";
import {
  getRebindRouteStats,
  handleRebindRequest,
  resetRebindRouteStats,
} from "../src/rebind-route.ts";

const VALID_HEX_KEY = "a".repeat(64);
const REBIND_URL = "https://id.developing.today/v1/internal/bindings/rebind";

test("handleRebindRequest enforces prefix, method, content-type, and key config with accurate stats", async () => {
  resetRebindRouteStats();

  const unrelated = await handleRebindRequest(new Request("https://id.developing.today/v1/health"), {});
  assert.equal(unrelated.status, 404);
  assert.equal(getRebindRouteStats().requestsTotal, 0);

  const badSubpath = await handleRebindRequest(
    new Request("https://id.developing.today/v1/internal/bindings/unknown", { method: "POST" }),
    {},
  );
  assert.equal(badSubpath.status, 404);

  const wrongMethod = await handleRebindRequest(new Request(REBIND_URL, { method: "GET" }), {});
  assert.equal(wrongMethod.status, 405);

  const wrongContentType = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "text/plain" },
      body: "{}",
    }),
    {},
  );
  assert.equal(wrongContentType.status, 415);

  const unconfigured = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: "{}",
    }),
    { REBIND_SERVICE_PUBLIC_KEY: "not-64-hex" },
  );
  assert.equal(unconfigured.status, 503);
  const unconfiguredBody = (await unconfigured.json()) as { error: string };
  assert.equal(unconfiguredBody.error, "rebind_service_unconfigured");

  const stats = getRebindRouteStats();
  assert.equal(stats.requestsTotal, 4);
  assert.equal(stats.unconfiguredRejections, 1);
});

test("handleRebindRequest rejects oversized and malformed payloads before registry writes", async () => {
  resetRebindRouteStats();
  const env = { REBIND_SERVICE_PUBLIC_KEY: VALID_HEX_KEY };

  const declaredTooLarge = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json", "content-length": "4097" },
      body: "{}",
    }),
    env,
  );
  assert.equal(declaredTooLarge.status, 413);

  const streamedTooLarge = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ pad: "x".repeat(4_200) }),
    }),
    env,
  );
  assert.equal(streamedTooLarge.status, 413);

  const badJson = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: "{bad json",
    }),
    env,
  );
  assert.equal(badJson.status, 400);

  const arrayBody = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: "[]",
    }),
    env,
  );
  assert.equal(arrayBody.status, 400);

  const missingFields = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ rebind_id: "r1" }),
    }),
    env,
  );
  assert.equal(missingFields.status, 400);
  assert.equal((await missingFields.json()).error, "invalid_rebind_record");
  assert.equal(getRebindRouteStats().invalidBodyRejections, 3);

  const nonStringField = await handleRebindRequest(
    new Request(REBIND_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        rebind_id: "r1",
        binding_id: "b1",
        old_iroh_id: "o1",
        new_iroh_id: "n1",
        effective_at: 12345,
        via: "recovery",
        service_signature: "sig",
        new_key_countersignature: "csig",
      }),
    }),
    env,
  );
  assert.equal(nonStringField.status, 400);
  assert.equal((await nonStringField.json()).error, "invalid_rebind_record");

  const stats = getRebindRouteStats();
  assert.equal(stats.bodyTooLargeRejections, 2);
  assert.equal(stats.invalidBodyRejections, 4);
  assert.equal(stats.requestsTotal, 6);
  assert.equal(stats.reboundsApplied, 0);

  resetRebindRouteStats();
  const cleared = getRebindRouteStats();
  assert.equal(cleared.requestsTotal, 0);
  assert.equal(cleared.bodyTooLargeRejections, 0);
  assert.equal(cleared.invalidBodyRejections, 0);
});
