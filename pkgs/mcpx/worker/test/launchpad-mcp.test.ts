import { describe, expect, it, vi } from "vitest";
import { LAUNCHPAD_CATALOG_SCOPE, LAUNCHPAD_CATALOG_TOOL, searchLaunchpadCatalog } from "../src/launchpad-mcp";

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
