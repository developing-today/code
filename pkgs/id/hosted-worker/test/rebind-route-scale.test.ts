import assert from "node:assert/strict";
import { test } from "node:test";
import {
  getRebindRouteStats,
  handleRebindRequest,
  resetRebindRouteStats,
} from "../src/rebind-route.ts";

const KEY_HEX = "a".repeat(64);
const BASE_RECORD = {
  rebind_id: "rebind-1",
  binding_id: "b".repeat(32),
  old_iroh_id: "1".repeat(64),
  new_iroh_id: "2".repeat(64),
  effective_at: "2026-12-23T00:00:00Z",
  via: "recovery",
  service_signature: "0".repeat(128),
  new_key_countersignature: "0".repeat(128),
};

function rebindReq(body: unknown): Request {
  return new Request("https://hosted.example/v1/internal/bindings/rebind", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

test("rebind route tracks unconfigured, oversized, and malformed body rejections", async () => {
  resetRebindRouteStats();

  const unconfigured = await handleRebindRequest(rebindReq(BASE_RECORD), {});
  assert.equal(unconfigured.status, 503);

  const oversized = await handleRebindRequest(rebindReq(JSON.stringify({ pad: "x".repeat(5000) })), {
    REBIND_SERVICE_PUBLIC_KEY: KEY_HEX,
  });
  assert.equal(oversized.status, 413);

  const badJson = await handleRebindRequest(rebindReq("{not-json"), {
    REBIND_SERVICE_PUBLIC_KEY: KEY_HEX,
  });
  assert.equal(badJson.status, 400);

  const extraKey = await handleRebindRequest(rebindReq({ ...BASE_RECORD, extra: "nope" }), {
    REBIND_SERVICE_PUBLIC_KEY: KEY_HEX,
  });
  assert.equal(extraKey.status, 400);

  const stats = getRebindRouteStats();
  assert.equal(stats.requestsTotal, 4);
  assert.equal(stats.unconfiguredRejections, 1);
  assert.equal(stats.bodyTooLargeRejections, 1);
  assert.equal(stats.invalidBodyRejections, 2);
  assert.equal(stats.keyCacheSize, 0);
});

test("rebind route caches decoded verifying-key bytes across repeated requests", async () => {
  resetRebindRouteStats();

  const r1 = await handleRebindRequest(rebindReq(BASE_RECORD), {
    REBIND_SERVICE_PUBLIC_KEY: KEY_HEX,
  });
  const r2 = await handleRebindRequest(rebindReq(BASE_RECORD), {
    REBIND_SERVICE_PUBLIC_KEY: KEY_HEX,
  });
  // Without TENANCY_DB, TenancyRegistry fails closed after key decode.
  assert.ok(r1.status >= 400);
  assert.ok(r2.status >= 400);

  const stats = getRebindRouteStats();
  assert.equal(stats.keyCacheMisses, 1);
  assert.equal(stats.keyCacheHits, 1);
  assert.equal(stats.keyCacheSize, 1);
});
