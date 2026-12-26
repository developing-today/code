// Scale, concurrency, and fail-closed edge-case hardening tests for
// src/initial-binding-route.ts (#20785).
// All auth, routing, method, content-type, body-size, and payload schema
// gates execute before D1 registry construction, enabling deterministic
// high-concurrency verification without external bindings.
import { test } from "node:test";
import assert from "node:assert/strict";
import { handleInitialBindingRequest } from "../src/initial-binding-route.ts";

const WRITE_TOKEN = "tenancy-secret-token-0243z";
const VALID_IROH_ID = "a".repeat(64);
const BASE_URL = "https://hosted-worker.example";

function validPayload(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    account: {
      account_id: "acct-001",
      sub: "sub-001",
      email_contact: "user@example.com",
      created_at: "2026-12-25T00:00:00Z",
      tier: "standard",
    },
    binding: {
      binding_id: "bind-001",
      account_id: "acct-001",
      iroh_id: VALID_IROH_ID,
      bound_at: "2026-12-25T00:00:00Z",
    },
    ...overrides,
  };
}

async function readJson(res: Response): Promise<Record<string, unknown>> {
  return (await res.json()) as Record<string, unknown>;
}

test("concurrent unknown routes and method mismatches fail closed without touching D1", async () => {
  const requests = [
    new Request(`${BASE_URL}/v1/health`, { method: "GET" }),
    new Request(`${BASE_URL}/v1/internal/tenancy/unknown`, { method: "GET" }),
    new Request(`${BASE_URL}/v1/internal/tenancy/account?sub=abc`, { method: "POST" }),
    new Request(`${BASE_URL}/v1/internal/tenancy/binding?binding_id=abc`, { method: "DELETE" }),
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, { method: "GET" }),
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, { method: "PUT" }),
  ];

  const results = await Promise.all(
    requests.map((req) => handleInitialBindingRequest(req, { TENANCY_REGISTRY_WRITE_TOKEN: WRITE_TOKEN })),
  );

  assert.equal(results[0].status, 404);
  assert.equal((await readJson(results[0])).error, "not_found");
  assert.equal(results[1].status, 404);
  assert.equal((await readJson(results[1])).error, "not_found");
  assert.equal(results[2].status, 405);
  assert.equal((await readJson(results[2])).error, "method_not_allowed");
  assert.equal(results[3].status, 405);
  assert.equal((await readJson(results[3])).error, "method_not_allowed");
  assert.equal(results[4].status, 405);
  assert.equal((await readJson(results[4])).error, "method_not_allowed");
  assert.equal(results[5].status, 405);
  assert.equal((await readJson(results[5])).error, "method_not_allowed");
});

test("read and write auth gates fail closed under 100 concurrent unconfigured or bad-token probes", async () => {
  const unconfigured = await Promise.all(
    Array.from({ length: 25 }, (_, i) =>
      handleInitialBindingRequest(
        new Request(`${BASE_URL}/v1/internal/tenancy/account?sub=user-${i}`, {
          method: "GET",
          headers: { authorization: `Bearer ${WRITE_TOKEN}` },
        }),
        { TENANCY_REGISTRY_WRITE_TOKEN: "   " },
      ),
    ),
  );
  for (const res of unconfigured) {
    assert.equal(res.status, 503);
    assert.equal((await readJson(res)).error, "registry_read_unconfigured");
  }

  const badAuth = await Promise.all(
    Array.from({ length: 75 }, (_, i) => {
      const isWrite = i % 3 === 0;
      const url = isWrite
        ? `${BASE_URL}/v1/internal/tenancy/initial-binding`
        : i % 3 === 1
          ? `${BASE_URL}/v1/internal/tenancy/account?sub=user-${i}`
          : `${BASE_URL}/v1/internal/tenancy/binding?binding_id=bind-${i}`;
      const headers: Record<string, string> = isWrite ? { "content-type": "application/json" } : {};
      if (i % 2 === 0) headers.authorization = `Bearer wrong-token-${i}`;
      return handleInitialBindingRequest(
        new Request(url, {
          method: isWrite ? "POST" : "GET",
          headers,
          body: isWrite ? JSON.stringify(validPayload()) : undefined,
        }),
        { TENANCY_REGISTRY_WRITE_TOKEN: WRITE_TOKEN },
      );
    }),
  );

  for (let i = 0; i < badAuth.length; i++) {
    assert.equal(badAuth[i].status, 401);
    const body = await readJson(badAuth[i]);
    assert.equal(body.error, i % 3 === 0 ? "registry_write_auth_required" : "registry_read_auth_required");
  }
});

test("GET query parameter validation rejects missing or whitespace sub and binding_id", async () => {
  const env = { TENANCY_REGISTRY_WRITE_TOKEN: WRITE_TOKEN };
  const auth = { authorization: `Bearer ${WRITE_TOKEN}` };

  const missingSub = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/account`, { method: "GET", headers: auth }),
    env,
  );
  assert.equal(missingSub.status, 400);
  assert.equal((await readJson(missingSub)).error, "invalid_account_subject");

  const blankSub = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/account?sub=%20%20`, { method: "GET", headers: auth }),
    env,
  );
  assert.equal(blankSub.status, 400);
  assert.equal((await readJson(blankSub)).error, "invalid_account_subject");

  const missingBinding = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/binding`, { method: "GET", headers: auth }),
    env,
  );
  assert.equal(missingBinding.status, 400);
  assert.equal((await readJson(missingBinding)).error, "invalid_binding_record");
});

test("POST initial-binding enforces content-type, 4096-byte body limit, JSON shape, and cross-field invariants", async () => {
  const env = { TENANCY_REGISTRY_WRITE_TOKEN: WRITE_TOKEN };
  const authJson = {
    authorization: `Bearer ${WRITE_TOKEN}`,
    "content-type": "application/json; charset=utf-8",
  };

  // Non-JSON content-type -> 415
  const wrongCt = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: { authorization: `Bearer ${WRITE_TOKEN}`, "content-type": "text/plain" },
      body: JSON.stringify(validPayload()),
    }),
    env,
  );
  assert.equal(wrongCt.status, 415);
  assert.equal((await readJson(wrongCt)).error, "content_type_required");

  // Unconfigured write token -> 503
  const noWriteToken = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: JSON.stringify(validPayload()),
    }),
    {},
  );
  assert.equal(noWriteToken.status, 503);
  assert.equal((await readJson(noWriteToken)).error, "registry_write_unconfigured");

  // Declared content-length > 4096 or non-digit -> 413
  const bigHeader = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: { ...authJson, "content-length": "4097" },
      body: "{}",
    }),
    env,
  );
  assert.equal(bigHeader.status, 413);
  assert.equal((await readJson(bigHeader)).error, "body_too_large");

  const badHeader = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: { ...authJson, "content-length": "not-a-number" },
      body: "{}",
    }),
    env,
  );
  assert.equal(badHeader.status, 413);
  assert.equal((await readJson(badHeader)).error, "body_too_large");

  // Streamed body > 4096 bytes -> 413
  const oversizedBody = JSON.stringify({ pad: "x".repeat(4200) });
  const tooLarge = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: oversizedBody,
    }),
    env,
  );
  assert.equal(tooLarge.status, 413);
  assert.equal((await readJson(tooLarge)).error, "body_too_large");

  // Malformed JSON and non-object JSON -> 400 invalid_body
  const badJson = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: "{not-json",
    }),
    env,
  );
  assert.equal(badJson.status, 400);
  assert.equal((await readJson(badJson)).error, "invalid_body");

  const arrayJson = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: "[]",
    }),
    env,
  );
  assert.equal(arrayJson.status, 400);
  assert.equal((await readJson(arrayJson)).error, "invalid_body");

  // Extra top-level keys -> 400 invalid_initial_binding
  const extraKey = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: JSON.stringify(validPayload({ extra: true })),
    }),
    env,
  );
  assert.equal(extraKey.status, 400);
  assert.equal((await readJson(extraKey)).error, "invalid_initial_binding");

  // Account/binding account_id mismatch -> 400 account_binding_mismatch
  const mismatch = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: JSON.stringify(
        validPayload({
          binding: {
            binding_id: "bind-001",
            account_id: "acct-999",
            iroh_id: VALID_IROH_ID,
            bound_at: "2026-12-25T00:00:00Z",
          },
        }),
      ),
    }),
    env,
  );
  assert.equal(mismatch.status, 400);
  assert.equal((await readJson(mismatch)).error, "account_binding_mismatch");

  // Non-64-lower-hex iroh_id -> 400 invalid_initial_binding
  const badHex = await handleInitialBindingRequest(
    new Request(`${BASE_URL}/v1/internal/tenancy/initial-binding`, {
      method: "POST",
      headers: authJson,
      body: JSON.stringify(
        validPayload({
          binding: {
            binding_id: "bind-001",
            account_id: "acct-001",
            iroh_id: "A".repeat(64),
            bound_at: "2026-12-25T00:00:00Z",
          },
        }),
      ),
    }),
    env,
  );
  assert.equal(badHex.status, 400);
  const badHexBody = await readJson(badHex);
  assert.equal(badHexBody.error, "invalid_initial_binding");
  assert.match(String(badHexBody.message), /iroh_id/);
});
