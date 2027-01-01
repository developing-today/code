import { describe, expect, it, vi } from "vitest";
import {
  LAUNCHPAD_CATALOG_SCOPE,
  LAUNCHPAD_CATALOG_TOOL,
  LAUNCHPAD_SCOPES,
  LAUNCHPAD_TOOL_DEFINITIONS,
  LAUNCHPAD_TOOL_REQUIRED_SCOPES,
  handleLaunchpadToolCall,
  searchLaunchpadCatalog,
  type LaunchpadEnv,
} from "../src/launchpad-mcp";
import { ID_SCOPES, ID_TOOL_DEFINITIONS, ID_TOOL_REQUIRED_SCOPES, handleIdToolCall } from "../src/id-mcp";
import { verifyEd25519Signature } from "../src/id-key-vault";
import { MemoryKV } from "./memory-kv";

const owner = {
  ownerVerified: true,
  scopes: [LAUNCHPAD_CATALOG_SCOPE],
  capabilities: [LAUNCHPAD_CATALOG_TOOL],
};

const seed = {
  id: "abyss-ledger",
  title: "Abyss Ledger",
  description: "Persistent roguelike",
  primaryGenre: "roguelike",
  service: false,
};

const fixtureResponse = (rows: unknown) =>
  new Response(JSON.stringify(rows), { headers: { "content-type": "application/json; charset=utf-8" } });

describe("private Launchpad catalog provider", () => {
  it("requires the verified owner and both exact grants before touching any upstream", async () => {
    const fetchCatalog = vi.fn();
    for (const caller of [
      undefined,
      { ...owner, ownerVerified: false },
      { ...owner, scopes: ["fleet:read"] },
      { ...owner, capabilities: ["launchpad.*"] },
      { ...owner, capabilities: [] },
    ]) {
      expect(await searchLaunchpadCatalog(caller, {}, fetchCatalog)).toEqual({
        ok: false,
        error: "forbidden_capability",
      });
    }
    expect(fetchCatalog).not.toHaveBeenCalled();
  });

  it("rejects input outside the query/limit schema without fetching", async () => {
    const fetchCatalog = vi.fn();
    for (const args of [
      null,
      [],
      { url: "https://example.test" },
      { cookie: "value" },
      { limit: 13 },
      { limit: 0 },
      { limit: 1.2 },
      { query: "x".repeat(97) },
      { query: 1 },
    ]) {
      expect(await searchLaunchpadCatalog(owner, args, fetchCatalog)).toEqual({
        ok: false,
        error: "invalid_args",
      });
    }
    expect(fetchCatalog).not.toHaveBeenCalled();
  });

  it("uses one fixed GET and projects bounded public fields with a canonical launch path", async () => {
    const fetchCatalog = vi.fn(async (_url: string, _init: RequestInit) =>
      fixtureResponse([
        { ...seed, id: "private-demo", visibility: "private" },
        { ...seed, id: "hidden-demo", hidden: true },
        { ...seed, id: "internal-demo", service: true },
        { ...seed, id: "../strange" },
        { ...seed, id: "x?side=effect" },
        { ...seed, id: "unknown-kind", service: undefined },
        { ...seed, launch: "https://example.test/private", owner_id: "account", permissions: ["hidden"] },
        { ...seed, description: "duplicate" },
        { ...seed, id: "other-game", title: "Other Game", description: "Not a match", primaryGenre: "racing" },
      ]),
    );
    expect(await searchLaunchpadCatalog(owner, { query: "RoGuElIkE", limit: 4 }, fetchCatalog)).toEqual({
      ok: true,
      results: [
        {
          id: "abyss-ledger",
          title: "Abyss Ledger",
          description: "Persistent roguelike",
          primary_genre: "roguelike",
          launch_path: "/try/player/?app=abyss-ledger",
        },
      ],
    });
    expect(fetchCatalog).toHaveBeenCalledOnce();
    const [url, init] = fetchCatalog.mock.calls[0]!;
    expect(url).toBe("https://id-launchpad.developing-today.workers.dev/try/player/catalog.json");
    expect(init.method).toBe("GET");
    expect(init.redirect).toBe("manual");
    expect(new Headers(init.headers).get("accept")).toBe("application/json");
    expect(new Headers(init.headers).has("cookie")).toBe(false);
    expect(new Headers(init.headers).has("authorization")).toBe(false);
    expect(init.body).toBeUndefined();
  });

  it("limits results and cleans upstream display values without exposing other fields", async () => {
    const fetchCatalog = async () =>
      fixtureResponse(
        Array.from({ length: 20 }, (_, j) => ({
          ...seed,
          id: "game-" + j,
          title: "\u202e" + "z".repeat(103),
          description: "d".repeat(330),
          primaryGenre: "genre\nname",
        })),
      );
    const result = await searchLaunchpadCatalog(owner, { limit: 12 }, fetchCatalog);
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.results).toHaveLength(12);
    expect(result.results[0]).toMatchObject({
      title: "z".repeat(100),
      description: "d".repeat(320),
      primary_genre: "genre name",
    });
    expect(result.results[11]?.launch_path).toBe("/try/player/?app=game-11");
  });

  it("fails closed on redirect (301/302/307/308), invalid JSON/schema and oversized response, including without length", async () => {
    const headers = { "content-type": "application/json" };
    for (const response of [
      Response.redirect("https://example.test/catalog"),
      new Response(null, { status: 301, headers: { location: "https://example.test/301" } }),
      new Response(null, { status: 302, headers: { location: "https://example.test/302" } }),
      new Response(null, { status: 307, headers: { location: "https://example.test/307" } }),
      new Response(null, { status: 308, headers: { location: "https://example.test/308" } }),
      new Response("[]", { headers: { "content-type": "text/html" } }),
      new Response("[", { headers }),
      fixtureResponse({ listings: [seed] }),
      fixtureResponse(Array(1025).fill(null)),
      new Response("[]", { headers: { ...headers, "content-length": "99999999" } }),
      new Response(new Uint8Array(769 * 1024), { headers }),
    ]) {
      expect(await searchLaunchpadCatalog(owner, {}, async () => response)).toEqual({
        ok: false,
        error: "catalog_unavailable",
      });
    }
  });
});

function makeKekB64(byte = 0x55): string {
  const bytes = new Uint8Array(32);
  bytes.fill(byte);
  return btoa(String.fromCharCode(...bytes));
}

describe("M3 full Launchpad API & id.whoami adapters", () => {
  const origin = "https://id-launchpad.developing-today.workers.dev";
  const challenge = `ID Launchpad sign-in\n${origin}\n${"b".repeat(64)}`;

  it("exports definitions matching required scopes for Launchpad and ID", () => {
    expect(LAUNCHPAD_TOOL_DEFINITIONS.length).toBe(Object.keys(LAUNCHPAD_TOOL_REQUIRED_SCOPES).length);
    for (const def of LAUNCHPAD_TOOL_DEFINITIONS) {
      expect(LAUNCHPAD_TOOL_REQUIRED_SCOPES[def.name]).toBeDefined();
    }
    expect(ID_TOOL_DEFINITIONS.length).toBe(Object.keys(ID_TOOL_REQUIRED_SCOPES).length);
    for (const def of ID_TOOL_DEFINITIONS) {
      expect(ID_TOOL_REQUIRED_SCOPES[def.name]).toBeDefined();
    }
  });

  it("fails closed with 503 when vault is unconfigured for authenticated Launchpad and id.whoami", async () => {
    const lpCtx = {
      clientId: "agent-lp-1",
      ownerVerified: true,
      grantedScopes: new Set([LAUNCHPAD_SCOPES.READ, LAUNCHPAD_SCOPES.WRITE]),
    };
    expect(await handleLaunchpadToolCall("launchpad.auth.status", {}, {}, lpCtx)).toMatchObject({
      ok: false,
      status: 503,
      error: "launchpad_unconfigured",
    });
    expect(await handleLaunchpadToolCall("launchpad.profile.get", {}, {}, lpCtx)).toMatchObject({
      ok: false,
      status: 503,
      error: "launchpad_unconfigured",
    });

    const idCtx = {
      clientId: "agent-id-1",
      ownerVerified: true,
      grantedScopes: new Set([ID_SCOPES.READ]),
    };
    expect(await handleIdToolCall("id.whoami", {}, {}, idCtx)).toMatchObject({
      ok: false,
      status: 503,
      error: "id_unconfigured",
    });
  });

  it("auto-provisions Ed25519 identity via id.whoami and launchpad.auth.status with zero private key leakage", async () => {
    const kv = new MemoryKV();
    const env: LaunchpadEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x77),
      LAUNCHPAD_ORIGIN: origin,
    };

    const idRes = await handleIdToolCall("id.whoami", {}, env, {
      clientId: "shared-agent",
      ownerVerified: true,
      grantedScopes: new Set([ID_SCOPES.READ]),
    });
    expect(idRes.ok).toBe(true);
    const lpRes = await handleLaunchpadToolCall("launchpad.auth.status", {}, env, {
      clientId: "shared-agent",
      ownerVerified: true,
      grantedScopes: new Set([LAUNCHPAD_SCOPES.READ]),
    });
    expect(lpRes.ok).toBe(true);
    expect(lpRes).toEqual(idRes);
    const serialized = JSON.stringify(idRes);
    expect(serialized).not.toContain("wrapped_seed_b64");
    expect(serialized).not.toContain("iv_b64");
    expect(serialized).not.toContain("__Host-launchpad");
  });

  it("authenticates via challenge-response and routes Launchpad read/write API tools with scope guards", async () => {
    const kv = new MemoryKV();
    const env: LaunchpadEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x88),
      LAUNCHPAD_ORIGIN: origin,
    };
    const seenPaths: Array<{ path: string; method: string; cookie: string | null }> = [];
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      const parsed = new URL(url);
      const headers = new Headers(init.headers);
      if (parsed.pathname === "/try/store/auth") {
        const body = JSON.parse(String(init.body)) as Record<string, unknown>;
        if (body.op === "key") {
          return new Response(JSON.stringify({ ticket: "t1", options: { challenge } }), {
            headers: { "content-type": "application/json" },
          });
        }
        const resp = body.response as { id: string; signature: string };
        expect(await verifyEd25519Signature(resp.id, challenge, resp.signature)).toBe(true);
        return new Response(JSON.stringify({ ok: true }), {
          headers: {
            "content-type": "application/json",
            "set-cookie": "__Host-launchpad=lp_cookie_secret; Path=/; Secure; HttpOnly; Max-Age=3600",
          },
        });
      }
      seenPaths.push({ path: parsed.pathname, method: init.method ?? "GET", cookie: headers.get("cookie") });
      return new Response(JSON.stringify({ ok: true, path: parsed.pathname }), {
        headers: { "content-type": "application/json" },
      });
    });

    const readCtx = {
      clientId: "agent-api",
      ownerVerified: true,
      grantedScopes: new Set([LAUNCHPAD_SCOPES.READ]),
    };
    const writeCtx = {
      clientId: "agent-api",
      ownerVerified: true,
      grantedScopes: new Set([LAUNCHPAD_SCOPES.READ, LAUNCHPAD_SCOPES.WRITE]),
    };

    expect((await handleLaunchpadToolCall("launchpad.profile.get", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect(
      (await handleLaunchpadToolCall("launchpad.graph.get", { reference: "ref-1" }, env, readCtx, fetchFn)).ok,
    ).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.store.api.get", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect(
      (await handleLaunchpadToolCall("launchpad.semantic.search", { query: "rogue" }, env, readCtx, fetchFn)).ok,
    ).toBe(true);
    expect(
      (await handleLaunchpadToolCall("launchpad.atlas.search", { query: "rogue" }, env, readCtx, fetchFn)).ok,
    ).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.community.circles", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.haven.api", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.realms.api", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.league.api", {}, env, readCtx, fetchFn)).ok).toBe(true);
    expect((await handleLaunchpadToolCall("launchpad.garden.api", {}, env, readCtx, fetchFn)).ok).toBe(true);

    // POST on surface APIs requires launchpad:write.
    expect(
      await handleLaunchpadToolCall("launchpad.haven.api", { method: "POST", body: { a: 1 } }, env, readCtx, fetchFn),
    ).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });
    expect(
      (await handleLaunchpadToolCall("launchpad.haven.api", { method: "POST", body: { a: 1 } }, env, writeCtx, fetchFn))
        .ok,
    ).toBe(true);
    expect(
      (await handleLaunchpadToolCall("launchpad.graph.post", { body: { op: "put" } }, env, writeCtx, fetchFn)).ok,
    ).toBe(true);
    expect(
      (await handleLaunchpadToolCall("launchpad.store.api.post", { body: { op: "save" } }, env, writeCtx, fetchFn)).ok,
    ).toBe(true);

    expect(seenPaths.map((p) => `${p.method} ${p.path}`)).toEqual([
      "GET /try/player/profile",
      "GET /try/graph/api",
      "GET /try/store/api",
      "GET /try/store/api/semantic",
      "GET /try/store/api/atlas",
      "GET /try/community/circles",
      "GET /try/haven/api",
      "GET /try/realms/api",
      "GET /try/league/api",
      "GET /try/garden/api",
      "POST /try/haven/api",
      "POST /try/graph/api",
      "POST /try/store/api",
    ]);
    for (const p of seenPaths) {
      expect(p.cookie).toBe("__Host-launchpad=lp_cookie_secret");
    }
  });
});
