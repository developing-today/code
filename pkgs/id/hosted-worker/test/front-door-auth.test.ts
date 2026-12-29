// #15479: the front door authenticates callers and resolves the
// binding/jurisdiction server-side from the credential. Oracle:
// client-supplied X-Binding-Id / X-Jurisdiction on their own grant
// NOTHING (the pre-#15479 behaviour let anyone name any binding);
// a valid credential reaches only its own binding; unauthenticated
// and mis-bound requests are refused with an explicit error before
// any namespace access.
import { mintWorldCallerContext } from "../src/world-caller-context.ts";
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/worker.ts";
import { UserDO, HDR_CSE, HDR_IROH } from "../src/user-do.ts";
import { frontDoorCallersFromEnv, StaticFrontDoorCallerDirectory } from "../src/front-door-auth.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_A = "caller-token-a";
const TOKEN_B = "caller-token-b";
const IROH_A = "11".repeat(32);

const CALLERS_AB = JSON.stringify([
  { token: TOKEN_A, bindingId: A, jurisdiction: "us", irohId: IROH_A },
  { token: TOKEN_B, bindingId: B, jurisdiction: "eu" },
]);

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  return {
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength, body: new Blob([v]).stream() } : null;
    },
    async put(key: string, value: Uint8Array) {
      objects.set(key, value);
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

/** The central registry, resolving every binding as active — the
 * registry gate is front-door.test.ts's subject; here it must not
 * be what refuses an authenticated caller. */
function registryDb(): TenancyDatabase {
  return {
    prepare(_query: string) {
      return {
        bind(bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return { binding_id: bindingId, binding_status: "active", account_state: "active" } as T;
            },
          };
        },
      };
    },
  };
}

/** DO-backed env, like front-door.test.ts. `callers: null` omits
 * FRONT_DOOR_CALLERS entirely (the unconfigured case) — a bare
 * `undefined` argument would fall back to the default directory. */
function makeEnv(callers: string | null = CALLERS_AB) {
  const calls = { stub: 0 };
  const userDO = new UserDO(
    {
      id: { name: A },
      storage: { sql: fakeSql() },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { BLOBS_US: fakeBucket() } as never,
  );
  const ns = {
    jurisdiction() {
      return ns;
    },
    idFromName(name: string) {
      return { name };
    },
    get() {
      return {
        fetch: (r: Request) => {
          calls.stub++;
          return userDO.fetch(r);
        },
      };
    },
  };
  const env: Record<string, unknown> = { USERS: ns, TENANCY_DB: registryDb() };
  if (callers !== null) env.FRONT_DOOR_CALLERS = callers;
  return { env: env as never, calls };
}

/** Recording-stub env: captures exactly what the front door forwards. */
function recordingEnv(callers: string) {
  const seen = { requests: [] as Request[], names: [] as string[], jurisdictions: [] as string[] };
  const ns = {
    jurisdiction(j: string) {
      seen.jurisdictions.push(j);
      return ns;
    },
    idFromName(name: string) {
      seen.names.push(name);
      return { name };
    },
    get() {
      return {
        fetch: async (r: Request) => {
          seen.requests.push(r);
          return new Response(JSON.stringify({ ok: true }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        },
      };
    },
  };
  return { env: { USERS: ns, TENANCY_DB: registryDb(), FRONT_DOOR_CALLERS: callers } as never, seen };
}

function req(path: string, headers: Record<string, string> = {}): Request {
  return new Request("https://hosted.example" + path, { headers });
}

test("forged binding headers without a credential are refused 401 before any namespace access", async () => {
  const { env, calls } = makeEnv();
  const r = await worker.fetch(req("/v1/state", { "x-binding-id": A, "x-jurisdiction": "us" }), env);
  assert.equal(r.status, 401);
  assert.equal(((await r.json()) as { error: string }).error, "unauthenticated_caller");
  assert.equal(calls.stub, 0, "the DO was never reached");
});

test("an unknown credential is refused 401, and a non-Bearer authorization is not a credential", async () => {
  const { env, calls } = makeEnv();
  const forged = await worker.fetch(
    req("/v1/state", { authorization: "Bearer not-a-real-token", "x-binding-id": A, "x-jurisdiction": "us" }),
    env,
  );
  assert.equal(forged.status, 401);
  assert.equal(((await forged.json()) as { error: string }).error, "invalid_caller_credential");
  const basic = await worker.fetch(req("/v1/state", { authorization: `Basic ${TOKEN_A}` }), env);
  assert.equal(basic.status, 401);
  assert.equal(((await basic.json()) as { error: string }).error, "unauthenticated_caller");
  assert.equal(calls.stub, 0);
});

test("with no caller directory configured the front door fails closed 503, headers and token notwithstanding", async () => {
  const { env, calls } = makeEnv(null);
  const r = await worker.fetch(
    req("/v1/state", { authorization: `Bearer ${TOKEN_A}`, "x-binding-id": A, "x-jurisdiction": "us" }),
    env,
  );
  assert.equal(r.status, 503);
  assert.equal(((await r.json()) as { error: string }).error, "front_door_auth_unconfigured");
  assert.equal(calls.stub, 0);
});

test("a malformed caller directory fails closed 503 instead of admitting a subset", async () => {
  for (const bad of ["not json", "[]", JSON.stringify([{ token: "t", bindingId: "google:123", jurisdiction: "us" }])]) {
    const { env, calls } = makeEnv(bad);
    const r = await worker.fetch(req("/v1/state", { authorization: "Bearer t" }), env);
    assert.equal(r.status, 503, bad);
    assert.equal(((await r.json()) as { error: string }).error, "front_door_auth_misconfigured");
    assert.equal(calls.stub, 0);
  }
});

test("a valid credential with no routing headers at all reaches its own binding, resolved server-side", async () => {
  const { env, calls } = makeEnv();
  const r = await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_A}` }), env);
  assert.equal(r.status, 200);
  const body = (await r.json()) as { binding_id: string; jurisdiction: string };
  assert.equal(body.binding_id, A);
  assert.equal(body.jurisdiction, "us");
  assert.equal(calls.stub, 1);
});

test("a valid credential naming another binding in a header is refused 403 as mis-bound", async () => {
  const { env, calls } = makeEnv();
  const r = await worker.fetch(
    req("/v1/state", { authorization: `Bearer ${TOKEN_A}`, "x-binding-id": B, "x-jurisdiction": "us" }),
    env,
  );
  assert.equal(r.status, 403);
  assert.equal(((await r.json()) as { error: string }).error, "caller_binding_mismatch");
  assert.equal(calls.stub, 0, "the DO was never reached");
});

test("a valid credential naming another jurisdiction in a header is refused 403 as mis-bound", async () => {
  const { env, calls } = makeEnv();
  const r = await worker.fetch(
    req("/v1/state", { authorization: `Bearer ${TOKEN_A}`, "x-binding-id": A, "x-jurisdiction": "eu" }),
    env,
  );
  assert.equal(r.status, 403);
  assert.equal(((await r.json()) as { error: string }).error, "caller_jurisdiction_mismatch");
  assert.equal(calls.stub, 0);
});

test("each credential routes only to its own binding and jurisdiction", async () => {
  const { env, seen } = recordingEnv(CALLERS_AB);
  const rb = await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_B}` }), env);
  assert.equal(rb.status, 200);
  assert.deepEqual(seen.names, [B]);
  assert.deepEqual(seen.jurisdictions, ["eu"]);
  // B's credential cannot be widened to A by a header, either.
  const widened = await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_B}`, "x-binding-id": A }), env);
  assert.equal(widened.status, 403);
  assert.deepEqual(seen.names, [B], "no further namespace access happened");
});

test("the ID key is forwarded only from the caller record; a client-supplied key is dropped", async () => {
  const { env, seen } = recordingEnv(CALLERS_AB);
  const forgedKey = "22".repeat(32);
  await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_A}`, "x-iroh-id": forgedKey }), env);
  assert.equal(seen.requests[0].headers.get(HDR_IROH), IROH_A, "the record's key, not the client's");
  // Caller B's record names no key: a client-supplied key stays dropped.
  await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_B}`, "x-iroh-id": forgedKey }), env);
  assert.equal(seen.requests[1].headers.get(HDR_IROH), null);
  assert.equal(seen.requests[1].headers.get("x-iroh-id"), null);
});

test("the caller credential itself is never forwarded to the object", async () => {
  const { env, seen } = recordingEnv(CALLERS_AB);
  await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_A}` }), env);
  assert.equal(seen.requests[0].headers.get("authorization"), null);
});

test("the CSE choice is forwarded only from the caller record; a client header naming it is dropped", async () => {
  const callers = JSON.stringify([
    { token: TOKEN_A, bindingId: A, jurisdiction: "us", clientSideEncryption: true },
    { token: TOKEN_B, bindingId: B, jurisdiction: "eu" },
  ]);
  const { env, seen } = recordingEnv(callers);
  await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_A}` }), env);
  assert.equal(seen.requests[0].headers.get(HDR_CSE), "1", "the record's choice");
  // Caller B's record names no choice: a client header stays dropped.
  await worker.fetch(req("/v1/state", { authorization: `Bearer ${TOKEN_B}`, "x-client-side-encryption": "1" }), env);
  assert.equal(seen.requests[1].headers.get(HDR_CSE), null);
  assert.equal(seen.requests[1].headers.get("x-client-side-encryption"), null);
});

// Oracle: standard JWS HS256 verified independently with Web Crypto; exact
// claims are the service-boundary contract, not world capability authority.
test("world caller context binds resolved identity, audience and short expiry", async () => {
  const secret = new Uint8Array(32).fill(42);
  const config = { secret, issuer: "https://hosted.example", audience: "world-service" };
  for (const jurisdiction of ["us", "eu", "fedramp"] as const) {
    const token = await mintWorldCallerContext({ bindingId: A, jurisdiction }, config, 1_800_000_000);
    const parts = token.split(".");
    assert.equal(parts.length, 3);
    assert.deepEqual(JSON.parse(Buffer.from(parts[0], "base64url").toString()), {
      alg: "HS256",
      typ: "id-world-caller+jwt",
    });
    assert.deepEqual(JSON.parse(Buffer.from(parts[1], "base64url").toString()), {
      iss: config.issuer,
      aud: config.audience,
      sub: A,
      jurisdiction,
      iat: 1_800_000_000,
      exp: 1_800_000_030,
    });
    assert.match(token, /^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/);
    const key = await crypto.subtle.importKey("raw", secret, { name: "HMAC", hash: "SHA-256" }, false, ["verify"]);
    const signature = Buffer.from(parts[2], "base64url");
    const message = new TextEncoder().encode(`${parts[0]}.${parts[1]}`);
    assert.equal(await crypto.subtle.verify("HMAC", key, signature, message), true);
    const tampered = new TextEncoder().encode(`${parts[0]}.${parts[1]}x`);
    assert.equal(await crypto.subtle.verify("HMAC", key, signature, tampered), false);
    const wrongKey = await crypto.subtle.importKey(
      "raw",
      new Uint8Array(32).fill(43),
      { name: "HMAC", hash: "SHA-256" },
      false,
      ["verify"],
    );
    assert.equal(await crypto.subtle.verify("HMAC", wrongKey, signature, message), false);
  }
});

test("world caller context refuses invalid key, identity, audience or clock", async () => {
  const caller = { bindingId: A, jurisdiction: "us" as const };
  const config = { secret: new Uint8Array(32), issuer: "worker", audience: "world-service" };
  for (const size of [0, 1, 31]) {
    await assert.rejects(mintWorldCallerContext(caller, { ...config, secret: new Uint8Array(size) }, 100));
  }
  for (const now of [-1, NaN, Infinity, 1.5, Number.MAX_SAFE_INTEGER]) {
    await assert.rejects(mintWorldCallerContext(caller, config, now));
  }
  for (const field of ["issuer", "audience"] as const) {
    await assert.rejects(mintWorldCallerContext(caller, { ...config, [field]: "" }, 100));
  }
  await assert.rejects(mintWorldCallerContext({ ...caller, bindingId: "" }, config, 100));
  await assert.rejects(mintWorldCallerContext({ ...caller, jurisdiction: "foreign" as never }, config, 100));
});

test("StaticFrontDoorCallerDirectory pre-encodes tokens, matches UTF-8 exactly, and exposes size", () => {
  const dir = new StaticFrontDoorCallerDirectory([
    { token: "tok-alpha", caller: { bindingId: A, jurisdiction: "us" } },
    { token: "tok-beta-λ", caller: { bindingId: B, jurisdiction: "eu" } },
  ]);
  assert.equal(dir.size, 2);
  assert.deepEqual(dir.resolve("tok-alpha"), { bindingId: A, jurisdiction: "us" });
  assert.deepEqual(dir.resolve("tok-beta-λ"), { bindingId: B, jurisdiction: "eu" });
  // Prefix, extension, and empty tokens must never match.
  assert.equal(dir.resolve("tok-alph"), undefined);
  assert.equal(dir.resolve("tok-alpha-extra"), undefined);
  assert.equal(dir.resolve(""), undefined);
  // Env-built directory rejects duplicate tokens and exposes parsed size.
  const fromEnv = frontDoorCallersFromEnv(CALLERS_AB) as StaticFrontDoorCallerDirectory;
  assert.equal(fromEnv.size, 2);
  assert.throws(
    () =>
      frontDoorCallersFromEnv(
        JSON.stringify([
          { token: TOKEN_A, bindingId: A, jurisdiction: "us" },
          { token: TOKEN_A, bindingId: B, jurisdiction: "eu" },
        ]),
      ),
    /same token twice/,
  );
});

test("frontDoorCallersFromEnv rejects array entries and whitespace/control-char tokens fail-closed", () => {
  for (const bad of [
    JSON.stringify([[]]),
    JSON.stringify([{ token: "   ", bindingId: A, jurisdiction: "us" }]),
    JSON.stringify([{ token: "tok with space", bindingId: A, jurisdiction: "us" }]),
    JSON.stringify([{ token: "tok\r\ninjected", bindingId: A, jurisdiction: "us" }]),
  ]) {
    assert.throws(() => frontDoorCallersFromEnv(bad), /failing closed/);
  }
  const direct = new StaticFrontDoorCallerDirectory([
    { token: "", caller: { bindingId: A, jurisdiction: "us" } },
    { token: "bad token", caller: { bindingId: B, jurisdiction: "eu" } },
  ]);
  assert.equal(direct.resolve(""), undefined);
  assert.equal(direct.resolve("bad token"), undefined);
  assert.equal(direct.resolve("tok\n"), undefined);
});
