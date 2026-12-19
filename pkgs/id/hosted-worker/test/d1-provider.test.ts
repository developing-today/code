// #15538: the Cloudflare D1 provider behind TenantOpsDO's provider
// seam. Oracle: the Cloudflare API reference for D1 databases (create
// is POST /accounts/{id}/d1/database with {name, jurisdiction}; list
// takes ?name= and answers result[] of {uuid, name}; delete is DELETE
// …/{uuid}), and the state machine's contract in tenant-ops.ts: every
// operation idempotent, retryable faults told apart from refusals,
// and the platform token never leaving the Authorization header.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CloudflareD1Provider,
  TENANT_D1_NAME_PREFIX,
  cloudflareD1ProviderFromEnv,
  tenantDatabaseName,
} from "../src/d1-provider.ts";
import { ProviderError, provisioningRequestId } from "../src/tenant-ops.ts";

const ACCOUNT = "0123456789abcdef0123456789abcdef";
const TOKEN = "test-token-value-never-echoed";
const TENANT = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REQUEST = provisioningRequestId(TENANT);
const NAME = `${TENANT_D1_NAME_PREFIX}${TENANT}`;

interface Seen {
  url: string;
  method: string;
  auth: string | null;
  body: unknown;
}

/** A fake D1 management API over an in-memory account. */
function fakeApi() {
  const dbs = new Map<string, { uuid: string; name: string; jurisdiction: string }>();
  const seen: Seen[] = [];
  let seq = 0;
  const script: Array<(req: Seen) => Response | null> = [];
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
  const fetchFn = async (input: string, init?: RequestInit): Promise<Response> => {
    const headers = new Headers(init?.headers);
    const req: Seen = {
      url: input,
      method: init?.method ?? "GET",
      auth: headers.get("authorization"),
      body: typeof init?.body === "string" ? JSON.parse(init.body) : undefined,
    };
    seen.push(req);
    const next = script.shift();
    if (next) {
      const scripted = next(req);
      if (scripted) return scripted;
    }
    const url = new URL(input);
    const base = `/client/v4/accounts/${ACCOUNT}/d1/database`;
    if (req.method === "POST" && url.pathname === base) {
      const { name, jurisdiction } = req.body as { name: string; jurisdiction: string };
      for (const db of dbs.values()) {
        if (db.name === name) return json({ success: false, errors: [{ code: 7502, message: "exists" }] }, 400);
      }
      const db = { uuid: `00000000-0000-0000-0000-00000000000${++seq}`, name, jurisdiction };
      dbs.set(db.uuid, db);
      return json({ success: true, errors: [], messages: [], result: db });
    }
    if (req.method === "GET" && url.pathname === base) {
      // The API's name filter is a search: it also answers near names.
      const q = url.searchParams.get("name") ?? "";
      const result = [...dbs.values()].filter((db) => db.name.includes(q));
      return json({ success: true, errors: [], messages: [], result });
    }
    if (req.method === "DELETE" && url.pathname.startsWith(`${base}/`)) {
      const uuid = url.pathname.slice(base.length + 1);
      if (!dbs.delete(uuid)) return json({ success: false, errors: [{ code: 7404, message: "missing" }] }, 404);
      return json({ success: true, errors: [], messages: [], result: null });
    }
    return json({ success: false }, 404);
  };
  return { dbs, seen, script, fetchFn, json };
}

function provider(api: ReturnType<typeof fakeApi>) {
  return new CloudflareD1Provider({ accountId: ACCOUNT, apiToken: TOKEN, fetch: api.fetchFn });
}

async function providerError(p: Promise<unknown>): Promise<ProviderError> {
  try {
    await p;
  } catch (e) {
    assert.ok(e instanceof ProviderError, `expected a ProviderError, got ${String(e)}`);
    assert.ok(!e.message.includes(TOKEN), "the token never appears in an error");
    return e;
  }
  assert.fail("expected a ProviderError");
}

test("the database name is a pure function of the request id", () => {
  assert.equal(tenantDatabaseName(REQUEST), NAME);
  assert.equal(tenantDatabaseName(REQUEST), tenantDatabaseName(provisioningRequestId(TENANT)));
  assert.throws(() => tenantDatabaseName("not-a-request"), ProviderError);
});

test("create posts the tenant's name and jurisdiction with the bearer token", async () => {
  const api = fakeApi();
  const handle = await provider(api).createDatabase({
    requestId: REQUEST,
    tenantId: TENANT,
    jurisdiction: "eu",
    backend: "d1",
  });
  assert.equal(handle.dbId, "00000000-0000-0000-0000-000000000001");
  assert.equal(handle.dbUrl, undefined, "a D1 database has no endpoint");
  assert.equal(api.seen.length, 1);
  assert.equal(api.seen[0].method, "POST");
  assert.equal(api.seen[0].url, `https://api.cloudflare.com/client/v4/accounts/${ACCOUNT}/d1/database`);
  assert.equal(api.seen[0].auth, `Bearer ${TOKEN}`);
  assert.deepEqual(api.seen[0].body, { name: NAME, jurisdiction: "eu" });
  assert.equal([...api.dbs.values()][0].jurisdiction, "eu");
});

test("find adopts only the exact name and refuses an ambiguous answer", async () => {
  const api = fakeApi();
  const p = provider(api);
  assert.equal(await p.findDatabase(REQUEST), null);
  // A near name the search also answers is not this tenant's database.
  api.dbs.set("near", { uuid: "near", name: `${NAME}-old`, jurisdiction: "us" });
  assert.equal(await p.findDatabase(REQUEST), null);
  const made = await p.createDatabase({ requestId: REQUEST, tenantId: TENANT, jurisdiction: "us", backend: "d1" });
  assert.deepEqual(await p.findDatabase(REQUEST), made);
  assert.ok(api.seen.at(-1)?.url.includes(`name=${NAME}`));
  api.dbs.set("dup", { uuid: "dup", name: NAME, jurisdiction: "us" });
  const err = await providerError(p.findDatabase(REQUEST));
  assert.equal(err.retryable, false);
});

test("a duplicate create is a refusal the machine's adoption lookup resolves", async () => {
  const api = fakeApi();
  const p = provider(api);
  const intent = { requestId: REQUEST, tenantId: TENANT, jurisdiction: "us" as const, backend: "d1" as const };
  const first = await p.createDatabase(intent);
  const err = await providerError(p.createDatabase(intent));
  assert.equal(err.retryable, false);
  assert.deepEqual(await p.findDatabase(REQUEST), first, "the existing database is found, never a second one");
  assert.equal(api.dbs.size, 1);
});

test("faults are retryable and refusals permanent", async () => {
  const api = fakeApi();
  const p = provider(api);
  const intent = { requestId: REQUEST, tenantId: TENANT, jurisdiction: "us" as const, backend: "d1" as const };
  for (const status of [408, 429, 500, 503]) {
    api.script.push(() => api.json({ success: false }, status));
    assert.equal((await providerError(p.createDatabase(intent))).retryable, true, `HTTP ${status}`);
  }
  for (const status of [400, 401, 403]) {
    api.script.push(() => api.json({ success: false }, status));
    assert.equal((await providerError(p.createDatabase(intent))).retryable, false, `HTTP ${status}`);
  }
  api.script.push(() => {
    throw new TypeError("network down");
  });
  assert.equal((await providerError(p.createDatabase(intent))).retryable, true, "network fault");
  api.script.push(() => api.json({ success: false }));
  assert.equal((await providerError(p.createDatabase(intent))).retryable, true, "success: false");
  api.script.push(() => new Response("<html>", { status: 200 }));
  assert.equal((await providerError(p.findDatabase(REQUEST))).retryable, true, "not JSON");
  assert.equal(api.dbs.size, 0);
});

test("a non-d1 backend is refused without calling the API", async () => {
  const api = fakeApi();
  const err = await providerError(
    provider(api).createDatabase({ requestId: REQUEST, tenantId: TENANT, jurisdiction: "us", backend: "turso" }),
  );
  assert.equal(err.retryable, false);
  assert.equal(api.seen.length, 0);
});

test("drop deletes by id and a database already gone is a success", async () => {
  const api = fakeApi();
  const p = provider(api);
  const made = await p.createDatabase({ requestId: REQUEST, tenantId: TENANT, jurisdiction: "us", backend: "d1" });
  await p.dropDatabase(made.dbId);
  assert.equal(api.seen.at(-1)?.method, "DELETE");
  assert.ok(api.seen.at(-1)?.url.endsWith(`/d1/database/${made.dbId}`));
  assert.equal(api.dbs.size, 0);
  await p.dropDatabase(made.dbId); // idempotent
  api.script.push(() => api.json({ success: false }, 502));
  assert.equal((await providerError(p.dropDatabase(made.dbId))).retryable, true);
  const bad = await providerError(p.dropDatabase("../other"));
  assert.equal(bad.retryable, false);
});

test("the env builder needs both bindings and a real account id", () => {
  assert.equal(cloudflareD1ProviderFromEnv({}), null);
  assert.equal(cloudflareD1ProviderFromEnv({ D1_PROVISIONING_ACCOUNT_ID: ACCOUNT }), null);
  assert.equal(cloudflareD1ProviderFromEnv({ D1_PROVISIONING_API_TOKEN: TOKEN }), null);
  assert.equal(
    cloudflareD1ProviderFromEnv({ D1_PROVISIONING_ACCOUNT_ID: "nope", D1_PROVISIONING_API_TOKEN: TOKEN }),
    null,
  );
  assert.ok(
    cloudflareD1ProviderFromEnv({ D1_PROVISIONING_ACCOUNT_ID: ACCOUNT, D1_PROVISIONING_API_TOKEN: TOKEN }) instanceof
      CloudflareD1Provider,
  );
});

test("findDatabase follows multi-page result_info, normalizes apiBase slashes, and validates timeoutMs", async () => {
  const seenSignals: Array<AbortSignal | null | undefined> = [];
  const seenUrls: string[] = [];
  const paginatedFetch = async (input: string, init?: RequestInit): Promise<Response> => {
    seenUrls.push(input);
    seenSignals.push(init?.signal);
    const url = new URL(input);
    const page = Number(url.searchParams.get("page") ?? "1");
    if (page === 1) {
      return new Response(
        JSON.stringify({
          success: true,
          result: [{ uuid: "near-1", name: `${NAME}-suffix` }],
          result_info: { page: 1, total_pages: 2 },
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    }
    return new Response(
      JSON.stringify({
        success: true,
        result: [{ uuid: "page2-uuid", name: NAME }],
        result_info: { page: 2, total_pages: 2 },
      }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  };

  assert.throws(
    () => new CloudflareD1Provider({ accountId: ACCOUNT, apiToken: TOKEN, timeoutMs: 0 }),
    /timeoutMs/,
  );

  const p = new CloudflareD1Provider({
    accountId: ACCOUNT,
    apiToken: TOKEN,
    apiBase: "https://api.cloudflare.com/client/v4///",
    timeoutMs: 5_000,
    fetch: paginatedFetch,
  });
  const found = await p.findDatabase(REQUEST);
  assert.deepEqual(found, { dbId: "page2-uuid" });
  assert.equal(seenUrls.length, 2);
  assert.ok(!seenUrls[0].includes("//accounts/"), "trailing slashes on apiBase are stripped");
  assert.ok(seenUrls[1].includes("&page=2"));
  assert.ok(seenSignals[0] instanceof AbortSignal);
});
