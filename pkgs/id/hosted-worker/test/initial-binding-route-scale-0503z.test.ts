// Scale, auth hardening, payload-cap, schema validation, and concurrency
// tests for initial-binding-route (Refs #15480, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import { handleInitialBindingRequest, type InitialBindingRouteEnv } from "../src/initial-binding-route.ts";
import type { TenancyDatabase, TenancyRegistryStatement } from "../src/tenancy-registry.ts";

const VALID_TOKEN = "shared-login-service-write-token-0503z";
const VALID_IROH_ID = "0123456789abcdef".repeat(4);

function makeReadMockDb(accounts: ReadonlyMap<string, Record<string, unknown>>): TenancyDatabase {
  return {
    prepare(query: string): TenancyRegistryStatement {
      let bound: Array<string | number | null> = [];
      const stmt: TenancyRegistryStatement = {
        bind(...values: Array<string | number | null>): TenancyRegistryStatement {
          bound = values;
          return stmt;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          if (query.includes("FROM account") && typeof bound[0] === "string") {
            const found = accounts.get(bound[0]);
            return (found ?? null) as T | null;
          }
          return null;
        },
        async run(): Promise<unknown> {
          return { success: true };
        },
      };
      return stmt;
    },
  };
}

function validPayload(overrides?: {
  accountId?: string;
  bindingAccountId?: string;
  irohId?: string;
  emailContact?: string | null;
}): Record<string, unknown> {
  const accountId = overrides?.accountId ?? "acct-0503z-001";
  return {
    account: {
      account_id: accountId,
      sub: "oidc|subject-0503z-001",
      email_contact: overrides?.emailContact === undefined ? "user@example.com" : overrides.emailContact,
      created_at: "2026-12-26T05:00:00Z",
      tier: "standard",
    },
    binding: {
      binding_id: "bind-0503z-001",
      account_id: overrides?.bindingAccountId ?? accountId,
      iroh_id: overrides?.irohId ?? VALID_IROH_ID,
      bound_at: "2026-12-26T05:00:00Z",
    },
  };
}

test("initial-binding-route rejects unknown paths with 404 and unsupported methods with 405", async () => {
  const env: InitialBindingRouteEnv = { TENANCY_REGISTRY_WRITE_TOKEN: VALID_TOKEN };

  const outside = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/health", { method: "GET" }),
    env,
  );
  assert.equal(outside.status, 404);

  const unknownSubpath = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/unknown", { method: "GET" }),
    env,
  );
  assert.equal(unknownSubpath.status, 404);

  const badWriteMethod = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", { method: "GET" }),
    env,
  );
  assert.equal(badWriteMethod.status, 405);

  const badAccountMethod = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/account?sub=s1", { method: "POST" }),
    env,
  );
  assert.equal(badAccountMethod.status, 405);

  const badBindingMethod = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/binding?binding_id=b1", { method: "DELETE" }),
    env,
  );
  assert.equal(badBindingMethod.status, 405);
});

test("initial-binding-route fails closed with 503 when write token is missing, blank, whitespace-bearing, or >4096 chars", async () => {
  const badTokens: ReadonlyArray<string | undefined> = [
    undefined,
    "",
    "   ",
    "token with spaces",
    "token\nnewline",
    "x".repeat(4097),
  ];

  for (const token of badTokens) {
    const env: InitialBindingRouteEnv = { TENANCY_REGISTRY_WRITE_TOKEN: token };
    const writeRes = await handleInitialBindingRequest(
      new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${VALID_TOKEN}` },
        body: JSON.stringify(validPayload()),
      }),
      env,
    );
    assert.equal(writeRes.status, 503);
    const writeBody = (await writeRes.json()) as { error?: string };
    assert.equal(writeBody.error, "registry_write_unconfigured");

    const readRes = await handleInitialBindingRequest(
      new Request("https://worker.example/v1/internal/tenancy/account?sub=oidc-1", {
        method: "GET",
        headers: { authorization: `Bearer ${VALID_TOKEN}` },
      }),
      env,
    );
    assert.equal(readRes.status, 503);
    const readBody = (await readRes.json()) as { error?: string };
    assert.equal(readBody.error, "registry_read_unconfigured");
  }
});

test("initial-binding-route enforces Bearer token auth, JSON content-type, and 4096-byte body cap", async () => {
  const env: InitialBindingRouteEnv = { TENANCY_REGISTRY_WRITE_TOKEN: VALID_TOKEN };

  for (const authHeader of [
    undefined,
    "",
    `Basic ${VALID_TOKEN}`,
    `Bearer ${VALID_TOKEN}x`,
    `Bearer ${VALID_TOKEN.slice(0, -1)}`,
    "Bearer wrong-token",
  ]) {
    const headers = new Headers({ "content-type": "application/json" });
    if (authHeader !== undefined) headers.set("authorization", authHeader);
    const res = await handleInitialBindingRequest(
      new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
        method: "POST",
        headers,
        body: JSON.stringify(validPayload()),
      }),
      env,
    );
    assert.equal(res.status, 401);
  }

  // Non-JSON content-type -> 415.
  const nonJson = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
      method: "POST",
      headers: {
        "content-type": "text/plain",
        authorization: `Bearer ${VALID_TOKEN}`,
      },
      body: JSON.stringify(validPayload()),
    }),
    env,
  );
  assert.equal(nonJson.status, 415);

  // Declared content-length > 4096 -> 413.
  const oversizedHeader = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "content-length": "4097",
        authorization: `Bearer ${VALID_TOKEN}`,
      },
      body: "{}",
    }),
    env,
  );
  assert.equal(oversizedHeader.status, 413);

  // Streamed body exceeding 4096 bytes -> 413.
  const oversizedStream = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${VALID_TOKEN}`,
      },
      body: JSON.stringify({ pad: "a".repeat(4200) }),
    }),
    env,
  );
  assert.equal(oversizedStream.status, 413);
});

test("initial-binding-route validates strict payload schema, account_id match, and 64-char hex iroh_id", async () => {
  const env: InitialBindingRouteEnv = { TENANCY_REGISTRY_WRITE_TOKEN: VALID_TOKEN };

  const mismatchRes = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${VALID_TOKEN}`,
      },
      body: JSON.stringify(validPayload({ accountId: "acct-a", bindingAccountId: "acct-b" })),
    }),
    env,
  );
  assert.equal(mismatchRes.status, 400);
  assert.equal(((await mismatchRes.json()) as { error?: string }).error, "account_binding_mismatch");

  for (const badIroh of [
    VALID_IROH_ID.slice(0, 63),
    `${VALID_IROH_ID}0`,
    VALID_IROH_ID.toUpperCase(),
    "g".repeat(64),
  ]) {
    const res = await handleInitialBindingRequest(
      new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${VALID_TOKEN}`,
        },
        body: JSON.stringify(validPayload({ irohId: badIroh })),
      }),
      env,
    );
    assert.equal(res.status, 400);
    assert.equal(((await res.json()) as { error?: string }).error, "invalid_initial_binding");
  }

  // Extra top-level key rejected.
  const extraKeyPayload = { ...validPayload(), extra: true };
  const extraRes = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/initial-binding", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${VALID_TOKEN}`,
      },
      body: JSON.stringify(extraKeyPayload),
    }),
    env,
  );
  assert.equal(extraRes.status, 400);
  assert.equal(((await extraRes.json()) as { error?: string }).error, "invalid_initial_binding");
});

test("initial-binding-route read endpoints handle parameter validation and 40 concurrent account lookups", async () => {
  const accounts = new Map<string, Record<string, unknown>>();
  for (let i = 0; i < 20; i += 1) {
    accounts.set(`oidc-sub-${i}`, {
      account_id: `acct-${i}`,
      sub: `oidc-sub-${i}`,
      state: "active",
      tier: "standard",
    });
  }
  const env: InitialBindingRouteEnv = {
    TENANCY_REGISTRY_WRITE_TOKEN: VALID_TOKEN,
    TENANCY_DB: makeReadMockDb(accounts),
  };

  // Blank sub / blank binding_id rejected with 400.
  const blankSub = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/account?sub=", {
      method: "GET",
      headers: { authorization: `Bearer ${VALID_TOKEN}` },
    }),
    env,
  );
  assert.equal(blankSub.status, 400);
  assert.equal(((await blankSub.json()) as { error?: string }).error, "invalid_account_subject");

  const blankBinding = await handleInitialBindingRequest(
    new Request("https://worker.example/v1/internal/tenancy/binding?binding_id=", {
      method: "GET",
      headers: { authorization: `Bearer ${VALID_TOKEN}` },
    }),
    env,
  );
  assert.equal(blankBinding.status, 400);
  assert.equal(((await blankBinding.json()) as { error?: string }).error, "invalid_binding_record");

  // A valid registry lookup returns 200 for both found and missing subjects.
  const reqs: Array<Promise<Response>> = [];
  for (let i = 0; i < 40; i += 1) {
    const sub = i < 20 ? `oidc-sub-${i}` : `missing-sub-${i}`;
    reqs.push(
      handleInitialBindingRequest(
        new Request(`https://worker.example/v1/internal/tenancy/account?sub=${encodeURIComponent(sub)}`, {
          method: "GET",
          headers: { authorization: `Bearer ${VALID_TOKEN}` },
        }),
        env,
      ),
    );
  }
  const responses = await Promise.all(reqs);
  assert.equal(responses.length, 40);
  for (const [i, response] of responses.entries()) {
    assert.equal(response.status, 200);
    assert.deepEqual(
      await response.json(),
      i < 20
        ? {
            result: "found",
            accountId: `acct-${i}`,
            sub: `oidc-sub-${i}`,
            state: "active",
            tier: "standard",
          }
        : { result: "missing" },
    );
  }
});
