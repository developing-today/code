import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import {
  SEMANTIC_EMBED_MODEL,
  atlasSearchResponse,
  cosineSimilarity,
  resetSemanticVectorCache,
  semanticSearchResponse,
} from "../src/store.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");

const TEST_LISTINGS = [
  {
    id: "river-raft",
    title: "River Raft",
    description: "Steer a raft through rapids and waterfalls.",
    category: "Games",
    primaryGenre: "racing",
    genres: ["racing", "arcade"],
    tags: ["water", "boat"],
  },
  {
    id: "baking-timer",
    title: "Baking Timer",
    description: "Sourdough fermentation schedule and oven timer.",
    category: "Tools",
    primaryGenre: "utility",
    genres: ["utility"],
    tags: ["cooking", "bread"],
    topics: ["cooking"],
  },
  {
    id: "dungeon-delve",
    title: "Dungeon Delve",
    description: "Explore dark subterranean caves with turn-based tactics.",
    category: "Games",
    primaryGenre: "roguelike",
    genres: ["roguelike", "rpg"],
    tags: ["dungeon"],
  },
  {
    id: "hidden-secret",
    title: "Hidden Secret App",
    description: "River raft waterfall secret.",
    hidden: true,
  },
  {
    id: "private-draft",
    title: "Private Draft",
    description: "River raft waterfall private.",
    visibility: "private",
  },
];

// Deterministic semantic vector fixture: 3 orthogonal conceptual axes [water/boat, cooking/bread, dungeon/rpg]
function mockEmbedText(text) {
  const s = String(text).toLowerCase();
  const v = [
    /river|raft|water|boat|rapid|sail|ocean/.test(s) ? 1.0 : 0.05,
    /bak|sourdough|oven|cook|bread|recipe|kitchen/.test(s) ? 1.0 : 0.05,
    /dungeon|cave|tactic|rogue|rpg|monster/.test(s) ? 1.0 : 0.05,
  ];
  return v;
}

function makeMockAI() {
  const calls = [];
  return {
    calls,
    async run(model, input) {
      calls.push({ model, count: input.text.length, texts: [...input.text] });
      return { data: input.text.map(mockEmbedText) };
    },
  };
}

test("oracle: /try/store/api/semantic ranks by cosine similarity, caches doc vectors, and excludes hidden/private listings", async () => {
  resetSemanticVectorCache();
  const ai = makeMockAI();
  const cache = new Map();

  // First request embeds public docs (3 public; 2 hidden/private excluded) + query (1)
  const res1 = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=ocean%20sailing&limit=5"),
    { AI: ai },
    { listings: TEST_LISTINGS, vectorCache: cache },
  );
  assert.equal(res1.status, 200);
  const body1 = await res1.json();
  assert.equal(body1.model, SEMANTIC_EMBED_MODEL);
  assert.equal(body1.results.length, 3, "only the 3 public listings should be indexed");
  assert.equal(body1.results[0].id, "river-raft");
  assert.ok(body1.results[0].score > body1.results[1].score);
  assert.equal(
    body1.results.some((r) => r.id === "hidden-secret" || r.id === "private-draft"),
    false,
    "hidden and private listings must never be embedded or returned",
  );
  assert.equal(ai.calls.length, 2, "first call should embed doc batch + query");
  assert.equal(ai.calls[0].count, 3);
  assert.equal(ai.calls[1].count, 1);

  // Second request reuses cached doc vectors and embeds ONLY the query
  const res2 = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=sourdough%20bread&limit=2"),
    { AI: ai },
    { listings: TEST_LISTINGS, vectorCache: cache },
  );
  assert.equal(res2.status, 200);
  const body2 = await res2.json();
  assert.equal(body2.results.length, 2, "must honor limit=2");
  assert.equal(body2.results[0].id, "baking-timer");
  assert.equal(ai.calls.length, 3, "second call must hit doc vector cache and only embed query");
  assert.equal(ai.calls[2].count, 1);
});

test("oracle: /try/store/api/semantic handles empty query, limit/k clamping, missing AI, and throwing AI cleanly", async () => {
  // Empty query -> 200 empty results without calling AI
  let called = false;
  const emptyRes = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=%20%20"),
    { AI: { async run() { called = true; return { data: [] }; } } },
  );
  assert.equal(emptyRes.status, 200);
  assert.deepEqual(await emptyRes.json(), { results: [] });
  assert.equal(called, false);

  // Missing env.AI -> 503 unavailable
  const noAi = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=racing"),
    {},
    { listings: TEST_LISTINGS, vectorCache: new Map() },
  );
  assert.equal(noAi.status, 503);
  assert.deepEqual(await noAi.json(), { results: [], unavailable: true });

  // Throwing env.AI -> 503 unavailable (fail closed, no crash)
  const errAi = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=racing"),
    { AI: { async run() { throw new Error("quota exceeded"); } } },
    { listings: TEST_LISTINGS, vectorCache: new Map() },
  );
  assert.equal(errAi.status, 503);
  assert.deepEqual(await errAi.json(), { results: [], unavailable: true });

  // k alias & limit clamping
  const ai = makeMockAI();
  const kRes = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=dungeon&k=1"),
    { AI: ai },
    { listings: TEST_LISTINGS, vectorCache: new Map() },
  );
  assert.equal(kRes.status, 200);
  const kBody = await kRes.json();
  assert.equal(kBody.results.length, 1);
  assert.equal(kBody.results[0].id, "dungeon-delve");

  // Non-GET/HEAD -> 405
  const postRes = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=dungeon", { method: "POST" }),
    { AI: ai },
  );
  assert.equal(postRes.status, 405);

  // Direct cosineSimilarity sanity
  assert.ok(Math.abs(cosineSimilarity(new Float32Array([1, 0]), new Float32Array([1, 0])) - 1) < 1e-6);
  assert.equal(cosineSimilarity(new Float32Array([1, 0]), new Float32Array([0, 1])), 0);
});

test("oracle: /try/store/api/atlas enforces session auth, ignores spoofed launchpad_user, checks scope echo, and extracts atlas-live only", async () => {
  const validActor = { id: "u-" + "a".repeat(64), guest: false };
  const guestActor = { id: "u-" + "0".repeat(64), guest: true };
  const doorEnv = {
    ATLAS_DOOR_URL: "https://pm-search-door.example",
    ATLAS_DOOR_TOKEN: "lp_secret_token_123",
  };

  // 1. Unauthenticated (null / guest) -> 401 without calling upstream
  let upstreamCalls = 0;
  const failIfCalled = async () => {
    upstreamCalls++;
    return new Response("{}");
  };
  for (const actor of [null, undefined, guestActor, { id: "u-" + "0".repeat(64), guest: false }, { id: "bad user!" }]) {
    const r = await atlasSearchResponse(
      new Request("https://launchpad.test/try/store/api/atlas?q=notes&launchpad_user=spoofed"),
      doorEnv,
      actor,
      { fetch: failIfCalled },
    );
    assert.equal(r.status, 401);
    assert.deepEqual(await r.json(), { results: [], authenticated: false });
  }
  assert.equal(upstreamCalls, 0);

  // 2. Unconfigured env -> 503
  const unconf = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=notes"),
    {},
    validActor,
    { fetch: failIfCalled },
  );
  assert.equal(unconf.status, 503);
  assert.deepEqual(await unconf.json(), { results: [], unavailable: true });

  // Non-HTTPS door URL rejected as unconfigured (503)
  const insecureDoor = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=notes"),
    { ATLAS_DOOR_URL: "http://pm-search-door.example", ATLAS_DOOR_TOKEN: "tok" },
    validActor,
    { fetch: failIfCalled },
  );
  assert.equal(insecureDoor.status, 503);

  // 3. Authenticated GET with spoofed launchpad_user query param -> strictly uses server actor.id
  let capturedReq = null;
  const mockFetchOk = async (url, init) => {
    capturedReq = { url, headers: init.headers, body: JSON.parse(init.body) };
    return Response.json({
      query: capturedReq.body.query,
      launchpadUser: validActor.id,
      groups: [
        {
          source: "github",
          status: "not_in_scope",
          results: [{ title: "Leaked GH", snippet: "Should be ignored" }],
        },
        {
          source: "atlas-live",
          status: "ok",
          results: [
            { title: "Project Notes", snippet: "Atlas live hit", url: "/try/store/?id=obsidian", score: 0.91 },
            { title: "Bad Link", snippet: "XSS link", url: "javascript:alert(1)", score: 0.5 },
          ],
        },
      ],
    });
  };

  const okRes = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=project&limit=5&launchpad_user=attacker"),
    doorEnv,
    validActor,
    { fetch: mockFetchOk },
  );
  assert.equal(okRes.status, 200);
  assert.equal(capturedReq.url, "https://pm-search-door.example/search");
  assert.equal(capturedReq.headers.authorization, "Bearer lp_secret_token_123");
  assert.equal(capturedReq.body.launchpad_user, validActor.id, "must NEVER forward spoofed launchpad_user");
  assert.equal(capturedReq.body.perSource, 5);
  const okBody = await okRes.json();
  assert.equal(okBody.source, "atlas-live");
  assert.equal(okBody.results.length, 2);
  assert.equal(okBody.results[0].title, "Project Notes");
  assert.equal(okBody.results[0].url, "/try/store/?id=obsidian");
  assert.equal(okBody.results[1].url, "", "javascript: URL must be sanitized to empty string");

  // 4. Authenticated POST with spoofed body launchpad_user -> still strictly uses server actor.id
  const postOk = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { origin: "https://launchpad.test", "content-type": "application/json" },
      body: JSON.stringify({ query: "project", launchpad_user: "victim", limit: 3 }),
    }),
    doorEnv,
    validActor,
    { fetch: mockFetchOk },
  );
  assert.equal(postOk.status, 200);
  assert.equal(capturedReq.body.launchpad_user, validActor.id);
  assert.equal(capturedReq.body.perSource, 3);
  assert.deepEqual(Object.keys(okBody).sort(), ["results", "source"]);
  assert.deepEqual(await postOk.json(), okBody);

  // Native clients can require an expected actor and the verified upstream echo.
  const native = (user = validActor.id, query = "project") =>
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: {
        origin: "https://launchpad.test",
        "content-type": "application/json",
        accept: "application/vnd.launchpad.atlas+json",
      },
      body: JSON.stringify({ query, launchpad_user: user, perSource: 8 }),
    });
  const scoped = await atlasSearchResponse(native(), doorEnv, validActor, { fetch: mockFetchOk });
  assert.equal(scoped.status, 200);
  assert.equal(scoped.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(await scoped.json(), {
    launchpadUser: validActor.id,
    groups: [{ source: "atlas-live", status: "ok", results: okBody.results }],
  });
  assert.equal(capturedReq.body.launchpad_user, validActor.id);
  assert.equal(capturedReq.body.perSource, 8);

  const other = "u-" + "b".repeat(64);
  for (const [request, actor, status] of [
    [native(), guestActor, 401],
    [native(other), validActor, 409],
    [native(null), validActor, 409],
    [native(validActor.id, " "), validActor, 400],
  ]) {
    const refused = await atlasSearchResponse(request, doorEnv, actor, { fetch: failIfCalled });
    assert.equal(refused.status, status);
    assert.deepEqual((await refused.json()).results, []);
  }
  assert.equal(upstreamCalls, 0);
  for (const [launchpadUser, results, status] of [
    [undefined, [{ title: "Wrong scope" }], 502],
    [other, [{ title: "Wrong user" }], 502],
    [validActor.id, undefined, 502],
    [validActor.id, [], 200],
  ]) {
    const groups = [{ source: "atlas-live", status: "ok", results }];
    const response = await atlasSearchResponse(native(), doorEnv, validActor, {
      fetch: async () => Response.json({ launchpadUser, groups }),
    });
    assert.equal(response.status, status);
    if (status === 200) assert.deepEqual(await response.json(), { launchpadUser, groups });
    else assert.deepEqual((await response.json()).results, []);
  }

  // Cross-origin POST -> 403
  const crossPost = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { origin: "https://evil.example", "content-type": "application/json" },
      body: JSON.stringify({ query: "project" }),
    }),
    doorEnv,
    validActor,
    { fetch: failIfCalled },
  );
  assert.equal(crossPost.status, 403);

  // 5. Scope-echo mismatch -> fail closed with 502
  const badEcho = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=project"),
    doorEnv,
    validActor,
    {
      fetch: async () =>
        Response.json({
          query: "project",
          launchpadUser: "u-" + "b".repeat(64),
          groups: [{ source: "atlas-live", status: "ok", results: [{ title: "Wrong user!" }] }],
        }),
    },
  );
  assert.equal(badEcho.status, 502);
  assert.deepEqual(await badEcho.json(), { results: [], error: "scope_mismatch" });

  // 6. atlas-live group error -> fail closed with 502
  const groupErr = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=project"),
    doorEnv,
    validActor,
    {
      fetch: async () =>
        Response.json({
          query: "project",
          launchpadUser: validActor.id,
          groups: [{ source: "atlas-live", status: "error", note: "upstream timeout", results: [] }],
        }),
    },
  );
  assert.equal(groupErr.status, 502);
  assert.deepEqual(await groupErr.json(), { results: [], unavailable: true });

  // 7. Upstream 500 / network error -> 503
  const upErr = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=project"),
    doorEnv,
    validActor,
    { fetch: async () => new Response("bad gateway", { status: 502 }) },
  );
  assert.equal(upErr.status, 503);
});

test("oracle: src/public.ts wires /try/store/api/semantic and /try/store/api/atlas cleanly with session identity lookup", () => {
  const pubSrc = readFileSync(resolve(PKG_DIR, "src/public.ts"), "utf8");
  const semIdx = pubSrc.indexOf('url.pathname === "/try/store/api/semantic"');
  const atlasIdx = pubSrc.indexOf('url.pathname === "/try/store/api/atlas"');
  const genericStoreIdx = pubSrc.indexOf('"/try/store/api",');
  assert.ok(semIdx > 0, "missing /try/store/api/semantic route in src/public.ts");
  assert.ok(atlasIdx > 0, "missing /try/store/api/atlas route in src/public.ts");
  assert.ok(semIdx < genericStoreIdx, "/try/store/api/semantic must dispatch before generic /try/store/api");
  assert.ok(atlasIdx < genericStoreIdx, "/try/store/api/atlas must dispatch before generic /try/store/api");
  assert.ok(pubSrc.includes("semanticSearchResponse("), "src/public.ts must invoke semanticSearchResponse");
  assert.ok(pubSrc.includes("atlasSearchResponse("), "src/public.ts must invoke atlasSearchResponse");
});

test("oracle: HEAD /try/store/api/semantic returns null body on empty q and empty listings, honors k when limit is empty, and blocks numeric/uppercase private flags", async () => {
  const ai = makeMockAI();

  // HEAD with empty q -> 200 with empty body
  const headEmptyQ = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=", { method: "HEAD" }),
    { AI: ai },
    { listings: TEST_LISTINGS, vectorCache: new Map() },
  );
  assert.equal(headEmptyQ.status, 200);
  assert.equal(await headEmptyQ.text(), "");

  // HEAD with empty publicListings -> 200 with empty body
  const headEmptyCorpus = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=river", { method: "HEAD" }),
    { AI: ai },
    { listings: [{ id: "h1", title: "Hidden", hidden: 1 }], vectorCache: new Map() },
  );
  assert.equal(headEmptyCorpus.status, 200);
  assert.equal(await headEmptyCorpus.text(), "");

  // ?limit=&k=1 must honor k=1 (empty limit string does not shadow k)
  const kFallback = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=river&limit=&k=1"),
    { AI: ai },
    { listings: TEST_LISTINGS, vectorCache: new Map() },
  );
  assert.equal(kFallback.status, 200);
  const kBody = await kFallback.json();
  assert.equal(kBody.results.length, 1);

  // filterPublicListings blocks truthy SQLite ints (hidden: 1, private: 1) and case-insensitive visibility: "PRIVATE"
  const mixedListings = [
    ...TEST_LISTINGS,
    { id: "sqlite-hidden", title: "River Hidden Int", description: "river raft", hidden: 1 },
    { id: "sqlite-private", title: "River Private Int", description: "river raft", private: 1 },
    { id: "upper-private", title: "River Upper Private", description: "river raft", visibility: "PRIVATE" },
  ];
  const pubRes = await semanticSearchResponse(
    new Request("https://launchpad.test/try/store/api/semantic?q=river&limit=20"),
    { AI: ai },
    { listings: mixedListings, vectorCache: new Map() },
  );
  assert.equal(pubRes.status, 200);
  const pubIds = (await pubRes.json()).results.map((r) => r.id);
  assert.equal(pubIds.includes("sqlite-hidden"), false);
  assert.equal(pubIds.includes("sqlite-private"), false);
  assert.equal(pubIds.includes("upper-private"), false);
});

test("oracle: /try/store/api/atlas enforces fail-closed POST CSRF (Origin + application/json) and rejects backslash/control-char URLs", async () => {
  const validActor = { id: "u-" + "a".repeat(64), guest: false };
  const doorEnv = {
    ATLAS_DOOR_URL: "https://pm-search-door.example",
    ATLAS_DOOR_TOKEN: "lp_secret_token_123",
  };
  let upstreamCalls = 0;
  const countFetch = async () => {
    upstreamCalls++;
    return Response.json({
      query: "phish",
      launchpadUser: validActor.id,
      groups: [
        {
          source: "atlas-live",
          status: "ok",
          results: [
            { title: "Backslash Redirect", snippet: "evil", url: "/\\evil.com/phish", score: 0.9 },
            { title: "Inner Backslash", snippet: "evil", url: "/try/store\\evil", score: 0.8 },
            { title: "Control Char", snippet: "evil", url: "/try/store\n/evil", score: 0.7 },
            { title: "Protocol Relative", snippet: "evil", url: "//evil.com/phish", score: 0.6 },
            { title: "Safe Relative", snippet: "ok", url: "/try/store/?id=obsidian", score: 0.5 },
            { title: "Safe HTTPS", snippet: "ok", url: "https://example.com/docs", score: 0.4 },
          ],
        },
      ],
    });
  };

  // 1. Omitted Origin on POST -> 403 (fail-closed)
  const noOrigin = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ query: "phish" }),
    }),
    doorEnv,
    validActor,
    { fetch: countFetch },
  );
  assert.equal(noOrigin.status, 403);

  // 2. Origin: null on POST -> 403
  const nullOrigin = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { origin: "null", "content-type": "application/json" },
      body: JSON.stringify({ query: "phish" }),
    }),
    doorEnv,
    validActor,
    { fetch: countFetch },
  );
  assert.equal(nullOrigin.status, 403);

  // 3. Non-JSON Content-Type (text/plain) on POST with matching Origin -> 403
  const textPlain = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { origin: "https://launchpad.test", "content-type": "text/plain" },
      body: JSON.stringify({ query: "phish" }),
    }),
    doorEnv,
    validActor,
    { fetch: countFetch },
  );
  assert.equal(textPlain.status, 403);

  // 4. Omitted Content-Type on POST -> 403
  const noCt = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: { origin: "https://launchpad.test" },
      body: JSON.stringify({ query: "phish" }),
    }),
    doorEnv,
    validActor,
    { fetch: countFetch },
  );
  assert.equal(noCt.status, 403);
  assert.equal(upstreamCalls, 0, "rejected CSRF POST requests must never reach upstream");

  // 5. Valid same-origin POST with charset parameter -> 200 and backslash/control URLs stripped
  const okPost = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas", {
      method: "POST",
      headers: {
        origin: "https://launchpad.test",
        "content-type": "application/json; charset=utf-8",
      },
      body: JSON.stringify({ query: "phish", limit: 10 }),
    }),
    doorEnv,
    validActor,
    { fetch: countFetch },
  );
  assert.equal(okPost.status, 200);
  const body = await okPost.json();
  assert.deepEqual(
    body.results.map((r) => r.url),
    ["", "", "", "", "/try/store/?id=obsidian", "https://example.com/docs"],
  );
});

