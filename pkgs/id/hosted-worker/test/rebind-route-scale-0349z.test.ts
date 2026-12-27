// HTTP boundary, streaming 4 KiB cap, service-key validation, and isolate
// telemetry tests for rebind-route (Refs #15480, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  getRebindRouteStats,
  handleRebindRequest,
  resetRebindRouteStats,
} from "../src/rebind-route.ts";

const VALID_KEY_HEX = "b".repeat(64);
const BASE_RECORD = {
  rebind_id: "rebind-0349z",
  binding_id: "c".repeat(32),
  old_iroh_id: "1".repeat(64),
  new_iroh_id: "2".repeat(64),
  effective_at: "2026-12-26T03:49:00Z",
  via: "recovery",
  service_signature: "0".repeat(128),
  new_key_countersignature: "0".repeat(128),
};

function makeReq(
  url: string,
  init: RequestInit = {},
): Request {
  return new Request(url, init);
}

test("handleRebindRequest enforces path, method, and content-type boundaries with exact telemetry", async () => {
  resetRebindRouteStats();

  // Paths outside /v1/internal/bindings/ return 404 without incrementing requestsTotal.
  const outside = await handleRebindRequest(
    makeReq("https://hosted.example/v1/other", { method: "POST" }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(outside.status, 404);
  assert.equal(getRebindRouteStats().requestsTotal, 0);

  // Unknown subpath under reserved prefix fails closed (404) and increments requestsTotal.
  const unknownSub = await handleRebindRequest(
    makeReq("https://hosted.example/v1/internal/bindings/unknown", { method: "POST" }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(unknownSub.status, 404);

  // Non-POST methods fail closed with 405.
  for (const method of ["GET", "PUT", "DELETE"]) {
    const res = await handleRebindRequest(
      makeReq("https://hosted.example/v1/internal/bindings/rebind", { method }),
      { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
    );
    assert.equal(res.status, 405);
  }

  // Missing or non-JSON content-type fails closed with 415.
  for (const ct of [undefined, "text/plain", "application/octet-stream"]) {
    const headers: Record<string, string> = ct === undefined ? {} : { "content-type": ct };
    const res = await handleRebindRequest(
      makeReq("https://hosted.example/v1/internal/bindings/rebind", {
        method: "POST",
        headers,
        body: JSON.stringify(BASE_RECORD),
      }),
      { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
    );
    assert.equal(res.status, 415);
  }

  // application/json with charset parameter passes content-type check (reaches key validation -> 503).
  const withCharset = await handleRebindRequest(
    makeReq("https://hosted.example/v1/internal/bindings/rebind", {
      method: "POST",
      headers: { "content-type": "application/json; charset=utf-8" },
      body: JSON.stringify(BASE_RECORD),
    }),
    {},
  );
  assert.equal(withCharset.status, 503);

  const stats = getRebindRouteStats();
  assert.equal(stats.requestsTotal, 8);
  assert.equal(stats.unconfiguredRejections, 1);
  assert.equal(stats.reboundsApplied, 0);
});

test("handleRebindRequest rejects malformed REBIND_SERVICE_PUBLIC_KEY formats with 503", async () => {
  resetRebindRouteStats();

  const badKeys: (string | undefined)[] = [
    undefined,
    "",
    "A".repeat(64),
    "a".repeat(63),
    "a".repeat(65),
    "g".repeat(64),
  ];

  for (const key of badKeys) {
    const res = await handleRebindRequest(
      makeReq("https://hosted.example/v1/internal/bindings/rebind", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(BASE_RECORD),
      }),
      key === undefined ? {} : { REBIND_SERVICE_PUBLIC_KEY: key },
    );
    assert.equal(res.status, 503);
    const body = (await res.json()) as { error: string };
    assert.equal(body.error, "rebind_service_unconfigured");
  }

  const stats = getRebindRouteStats();
  assert.equal(stats.unconfiguredRejections, badKeys.length);
  assert.equal(stats.keyCacheSize, 0);
});

test("handleRebindRequest enforces 4096-byte cap on declared content-length and chunked streams", async () => {
  resetRebindRouteStats();

  // Declared content-length invalid or > 4096 fails fast with 413.
  for (const cl of ["4097", "-1", "abc"]) {
    const res = await handleRebindRequest(
      makeReq("https://hosted.example/v1/internal/bindings/rebind", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "content-length": cl,
        },
        body: "{}",
      }),
      { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
    );
    assert.equal(res.status, 413);
  }

  // A complete 4096-byte JSON body reaches schema validation.
  const boundary = await handleRebindRequest(
    makeReq("https://hosted.example/v1/internal/bindings/rebind", {
      method: "POST",
      headers: { "content-type": "application/json", "content-length": "4096" },
      body: "{}".padEnd(4096),
    }),
    { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
  );
  assert.equal(boundary.status, 400);
  assert.equal((await boundary.json()).error, "invalid_rebind_record");

  // Streaming body without content-length exceeding 4096 bytes cancels reader and returns 413.
  let cancelled = false;
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(new Uint8Array(2048).fill(0x61));
      controller.enqueue(new Uint8Array(2049).fill(0x62));
      // Leave a byte unread. A drained and closed source cannot observe cancel().
      controller.enqueue(new Uint8Array([0x63]));
      controller.close();
    },
    cancel() {
      cancelled = true;
    },
  });
  const streamedReq = new Request("https://hosted.example/v1/internal/bindings/rebind", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: stream,
    duplex: "half",
  } as RequestInit);
  const streamedRes = await handleRebindRequest(streamedReq, {
    REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX,
  });
  assert.equal(streamedRes.status, 413);
  assert.equal((await streamedRes.json()).error, "body_too_large");
  assert.equal(cancelled, true);

  assert.equal(getRebindRouteStats().bodyTooLargeRejections, 4);
});

test("handleRebindRequest rejects non-object JSON and exact-schema mismatches and resets stats cleanly", async () => {
  resetRebindRouteStats();

  const badBodies: string[] = [
    "null",
    "[]",
    '"hello"',
    "42",
    JSON.stringify({ ...BASE_RECORD, extra_field: "x" }),
    JSON.stringify({ rebind_id: "only-one-key" }),
    ...Object.keys(BASE_RECORD).map((key) => JSON.stringify({ ...BASE_RECORD, [key]: 123 })),
    JSON.stringify({ ...BASE_RECORD, via: 123, binding_id: null }),
  ];

  for (const [i, raw] of badBodies.entries()) {
    const res = await handleRebindRequest(
      makeReq("https://hosted.example/v1/internal/bindings/rebind", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: raw,
      }),
      { REBIND_SERVICE_PUBLIC_KEY: VALID_KEY_HEX },
    );
    assert.equal(res.status, 400);
    // Count rejected requests once, including records with multiple invalid fields.
    assert.equal(getRebindRouteStats().invalidBodyRejections, i + 1);
  }

  assert.equal(getRebindRouteStats().reboundsApplied, 0);

  resetRebindRouteStats();
  assert.deepEqual(getRebindRouteStats(), {
    requestsTotal: 0,
    keyCacheHits: 0,
    keyCacheMisses: 0,
    keyCacheSize: 0,
    unconfiguredRejections: 0,
    invalidBodyRejections: 0,
    bodyTooLargeRejections: 0,
    reboundsApplied: 0,
  });
});
