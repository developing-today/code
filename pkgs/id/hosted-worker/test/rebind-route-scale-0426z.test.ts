import assert from "node:assert/strict";
import { test } from "node:test";
import { getRebindRouteStats, handleRebindRequest, resetRebindRouteStats } from "../src/rebind-route.ts";

const VALID_KEY_HEX = "a".repeat(64);
const BASE_RECORD = {
  rebind_id: "rebind-0426z-1",
  binding_id: "b".repeat(32),
  old_iroh_id: "1".repeat(64),
  new_iroh_id: "2".repeat(64),
  effective_at: "2026-12-25T04:26:00Z",
  via: "recovery",
  service_signature: "0".repeat(128),
  new_key_countersignature: "0".repeat(128),
};

function makeRebindRequest(
  body: BodyInit | null,
  overrides: { url?: string; method?: string; headers?: Record<string, string> } = {},
): Request {
  return new Request(overrides.url ?? "https://hosted.example/v1/internal/bindings/rebind", {
    method: overrides.method ?? "POST",
    headers: overrides.headers ?? { "content-type": "application/json; charset=utf-8" },
    body,
  });
}

test("rebind route fails closed on prefix, method, content-type, and unconfigured key", async () => {
  resetRebindRouteStats();

  // Outside reserved prefix does not increment requestsTotal
  const outside = await handleRebindRequest(
    makeRebindRequest(null, { url: "https://hosted.example/v1/other", method: "GET" }),
    {},
  );
  assert.equal(outside.status, 404);
  assert.equal(getRebindRouteStats().requestsTotal, 0);

  // Unknown path under reserved prefix increments requestsTotal and fails closed
  const unknown = await handleRebindRequest(
    makeRebindRequest(null, { url: "https://hosted.example/v1/internal/bindings/unknown", method: "POST" }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(unknown.status, 404);
  assert.equal((await unknown.json()).error, "not_found");

  // Wrong HTTP method returns 405
  const wrongMethod = await handleRebindRequest(
    makeRebindRequest(null, { method: "PUT" }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(wrongMethod.status, 405);
  assert.equal((await wrongMethod.json()).error, "method_not_allowed");

  // Wrong content-type returns 415
  const wrongType = await handleRebindRequest(
    makeRebindRequest(JSON.stringify(BASE_RECORD), { headers: { "content-type": "text/plain" } }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(wrongType.status, 415);
  assert.equal((await wrongType.json()).error, "content_type_required");

  // Missing, uppercase, and short verifying keys return 503 and increment unconfiguredRejections
  for (const badKey of [undefined, "A".repeat(64), "a".repeat(63), "z".repeat(64)]) {
    const res = await handleRebindRequest(makeRebindRequest(JSON.stringify(BASE_RECORD)), {
      REBIND_SERVICE_PUBLIC_KEY: badKey,
    });
    assert.equal(res.status, 503);
    assert.equal((await res.json()).error, "rebind_service_unconfigured");
  }
  const stats = getRebindRouteStats();
  assert.equal(stats.requestsTotal, 7);
  assert.equal(stats.unconfiguredRejections, 4);
  assert.equal(stats.reboundsApplied, 0);
});

test("rebind route enforces 4096-byte declared and streamed caps and strict schema", async () => {
  resetRebindRouteStats();

  // Declared content-length over 4096 bytes fails fast with 413
  const declaredTooLarge = await handleRebindRequest(
    makeRebindRequest("{}", {
      headers: { "content-type": "application/json", "content-length": "4097" },
    }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(declaredTooLarge.status, 413);
  assert.equal((await declaredTooLarge.json()).error, "body_too_large");

  // Non-numeric content-length also fails closed with 413
  const badContentLength = await handleRebindRequest(
    makeRebindRequest("{}", {
      headers: { "content-type": "application/json", "content-length": "100, 100" },
    }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(badContentLength.status, 413);

  // Streamed body exceeding 4096 bytes without declared content-length fails with 413
  const oversizedPayload = JSON.stringify({ ...BASE_RECORD, rebind_id: "r".repeat(4200) });
  const streamedTooLarge = await handleRebindRequest(makeRebindRequest(oversizedPayload), {
    REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX,
  });
  assert.equal(streamedTooLarge.status, 413);

  // Malformed JSON, array JSON, extra key, missing key, and non-string field fail with 400
  const invalidCases: Array<{ body: string; expectedError: string }> = [
    { body: "{not-json", expectedError: "invalid_body" },
    { body: "[]", expectedError: "invalid_body" },
    { body: "null", expectedError: "invalid_body" },
    { body: JSON.stringify({ ...BASE_RECORD, extra: "nope" }), expectedError: "invalid_rebind_record" },
    { body: JSON.stringify({ ...BASE_RECORD, rebind_id: 42 }), expectedError: "invalid_rebind_record" },
  ];
  for (const c of invalidCases) {
    const res = await handleRebindRequest(makeRebindRequest(c.body), {
      REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX,
    });
    assert.equal(res.status, 400);
    assert.equal((await res.json()).error, c.expectedError);
  }

  const stats = getRebindRouteStats();
  assert.equal(stats.bodyTooLargeRejections, 3);
  assert.equal(stats.invalidBodyRejections, invalidCases.length);

  resetRebindRouteStats();
  const afterReset = getRebindRouteStats();
  assert.equal(afterReset.requestsTotal, 0);
  assert.equal(afterReset.bodyTooLargeRejections, 0);
  assert.equal(afterReset.invalidBodyRejections, 0);
  assert.equal(afterReset.keyCacheSize, 0);
});
