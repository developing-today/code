import assert from "node:assert/strict";
import test from "node:test";
import { handleInitialBindingRequest } from "../src/initial-binding-route.ts";

const WRITE_URL = "https://id.developing.today/v1/internal/tenancy/initial-binding";
const ACCOUNT_URL = "https://id.developing.today/v1/internal/tenancy/account";
const BINDING_URL = "https://id.developing.today/v1/internal/tenancy/binding";
const TOKEN = "test-tenancy-write-token-2105z";

function makeValidPayload(overrides?: {
  accountId?: string;
  bindingAccountId?: string;
  irohId?: string;
}) {
  return {
    account: {
      account_id: overrides?.accountId ?? "acct-1",
      sub: "oidc|user-1",
      email_contact: "user@example.com",
      created_at: "2026-12-25T21:05:00Z",
      tier: "free",
    },
    binding: {
      binding_id: "bind-1",
      account_id: overrides?.bindingAccountId ?? "acct-1",
      iroh_id: overrides?.irohId ?? "a".repeat(64),
      bound_at: "2026-12-25T21:05:00Z",
    },
  };
}

test("handleInitialBindingRequest enforces auth, method, and query guardrails on read routes", async () => {
  const nonPrefix = await handleInitialBindingRequest(new Request("https://id.developing.today/v1/other"), {});
  assert.equal(nonPrefix.status, 404);

  const badMethod = await handleInitialBindingRequest(new Request(ACCOUNT_URL, { method: "POST" }), {});
  assert.equal(badMethod.status, 405);

  const unconfigured = await handleInitialBindingRequest(new Request(`${ACCOUNT_URL}?sub=abc`), {});
  assert.equal(unconfigured.status, 503);

  const wrongToken = await handleInitialBindingRequest(
    new Request(`${ACCOUNT_URL}?sub=abc`, { headers: { authorization: "Bearer wrong-token" } }),
    { TENANCY_REGISTRY_WRITE_TOKEN: TOKEN },
  );
  assert.equal(wrongToken.status, 401);

  const blankSub = await handleInitialBindingRequest(
    new Request(`${ACCOUNT_URL}?sub=%20%20`, { headers: { authorization: `Bearer ${TOKEN}` } }),
    { TENANCY_REGISTRY_WRITE_TOKEN: TOKEN },
  );
  assert.equal(blankSub.status, 400);
  const blankSubBody = (await blankSub.json()) as { error: string };
  assert.equal(blankSubBody.error, "invalid_account_subject");

  const blankBinding = await handleInitialBindingRequest(
    new Request(`${BINDING_URL}?binding_id=`, { headers: { authorization: `Bearer ${TOKEN}` } }),
    { TENANCY_REGISTRY_WRITE_TOKEN: TOKEN },
  );
  assert.equal(blankBinding.status, 400);
  const blankBindingBody = (await blankBinding.json()) as { error: string };
  assert.equal(blankBindingBody.error, "invalid_binding_record");
});

test("handleInitialBindingRequest validates write route headers, auth, body size, and record invariants", async () => {
  const env = { TENANCY_REGISTRY_WRITE_TOKEN: TOKEN };
  const authHeaders = {
    "content-type": "application/json",
    authorization: `Bearer ${TOKEN}`,
  };

  const wrongMethod = await handleInitialBindingRequest(new Request(WRITE_URL, { method: "GET" }), env);
  assert.equal(wrongMethod.status, 405);

  const wrongContentType = await handleInitialBindingRequest(
    new Request(WRITE_URL, { method: "POST", headers: { "content-type": "text/plain" }, body: "{}" }),
    env,
  );
  assert.equal(wrongContentType.status, 415);

  const missingToken = await handleInitialBindingRequest(
    new Request(WRITE_URL, { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }),
    {},
  );
  assert.equal(missingToken.status, 503);

  const oversized = await handleInitialBindingRequest(
    new Request(WRITE_URL, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify({ pad: "z".repeat(4_200) }),
    }),
    env,
  );
  assert.equal(oversized.status, 413);

  const extraKey = await handleInitialBindingRequest(
    new Request(WRITE_URL, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify({ ...makeValidPayload(), extra: true }),
    }),
    env,
  );
  assert.equal(extraKey.status, 400);

  const mismatch = await handleInitialBindingRequest(
    new Request(WRITE_URL, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify(makeValidPayload({ accountId: "acct-1", bindingAccountId: "acct-2" })),
    }),
    env,
  );
  assert.equal(mismatch.status, 400);
  const mismatchBody = (await mismatch.json()) as { error: string };
  assert.equal(mismatchBody.error, "account_binding_mismatch");

  const badIrohId = await handleInitialBindingRequest(
    new Request(WRITE_URL, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify(makeValidPayload({ irohId: "A".repeat(64) })),
    }),
    env,
  );
  assert.equal(badIrohId.status, 400);
  const badIrohBody = (await badIrohId.json()) as { error: string };
  assert.equal(badIrohBody.error, "invalid_initial_binding");
});
