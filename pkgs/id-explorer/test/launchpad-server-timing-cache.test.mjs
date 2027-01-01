// Unit tests for #28328: id-launchpad Server-Timing instrumentation and
// strict fail-open public edge cache fast-path on /version, favicons, and /try/r2/manifest.
// Executes the genuine bundled pkgs/id-explorer/src/public.ts module (no duplicated logic).
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { build } from "esbuild";

const bundleDirs = new Set();
async function loadPublicWorker() {
  const { outputFiles } = await build({
    entryPoints: [new URL("../src/public.ts", import.meta.url).pathname],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const tempBundleDir = mkdtempSync(join(tmpdir(), "launchpad-edge-cache-"));
  bundleDirs.add(tempBundleDir);
  const file = join(tempBundleDir, "public.mjs");
  writeFileSync(file, outputFiles[0].text, "utf8");
  return import("file://" + file);
}
test.after(() => {
  for (const tempBundleDir of bundleDirs) rmSync(tempBundleDir, { recursive: true, force: true });
});

function createFakeCache() {
  const store = new Map();
  const stats = { matches: 0, puts: 0, matchedUrls: [], putUrls: [] };
  return {
    store,
    stats,
    async match(req) {
      stats.matches++;
      const key = typeof req === "string" ? req : req.url;
      stats.matchedUrls.push(key);
      const hit = store.get(key);
      return hit ? hit.clone() : undefined;
    },
    async put(req, res) {
      stats.puts++;
      const key = typeof req === "string" ? req : req.url;
      stats.putUrls.push(key);
      store.set(key, res.clone());
    },
  };
}

function withFakeCaches(cache, fn) {
  const prevDescriptor = Object.getOwnPropertyDescriptor(globalThis, "caches");
  Object.defineProperty(globalThis, "caches", {
    configurable: true,
    writable: true,
    value: cache === undefined ? undefined : { default: cache },
  });
  return Promise.resolve()
    .then(fn)
    .finally(() => {
      if (prevDescriptor) {
        Object.defineProperty(globalThis, "caches", prevDescriptor);
      } else {
        delete globalThis.caches;
      }
    });
}

function makeFakeEnv(overrides = {}) {
  const stubStore = {
    idFromName: (n) => ({ toString: () => n }),
    get: () => ({
      async fetch() {
        return Response.json(
          { schema: "id.leaderboard/v1", items: [] },
          {
            status: 200,
            headers: { "server-timing": "upstream;dur=4.50", "cache-control": "private, no-store" },
          },
        );
      },
    }),
  };
  const stubStarter = {
    async fetch() {
      return new Response("<!doctype html><html><body>ok</body></html>", {
        status: 200,
        headers: {
          "content-type": "text/html; charset=utf-8",
          "content-security-policy": "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'",
          "server-timing": "assets;dur=2.10",
        },
      });
    },
  };
  const stubDb = {
    prepare() {
      const stmt = {
        bind: () => stmt,
        first: async () => null,
        all: async () => ({ results: [] }),
        run: async () => ({ success: true }),
      };
      return stmt;
    },
    batch: async () => [],
  };
  return {
    VERSION: "deadbeef1234",
    STORE: stubStore,
    STARTER: stubStarter,
    GRAPH: stubDb,
    ...overrides,
  };
}

const SERVER_TIMING_COMPUTE_RE = /(?:^|,\s*)compute;dur=\d+\.\d{2}(?:,|$)/;

test("oracle: appendServerTiming preserves existing tokens and ignores blanks", async () => {
  const mod = await loadPublicWorker();
  const h = new Headers();
  mod.appendServerTiming(h, ["", "  ", "compute;dur=1.25"]);
  assert.equal(h.get("server-timing"), "compute;dur=1.25");

  h.set("server-timing", "db;dur=3.10");
  mod.appendServerTiming(h, ["compute;dur=4.20"]);
  assert.equal(h.get("server-timing"), "db;dur=3.10, compute;dur=4.20");
});

test("oracle: repeated unpersonalized GET on /version, favicons, and /try/r2/manifest yields MISS then HIT", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  const cache = createFakeCache();
  const env = makeFakeEnv();

  await withFakeCaches(cache, async () => {
    const publicPaths = [
      ["/version", 200],
      ["/favicon.ico", 204],
      ["/try/super/favicon.ico", 204],
      ["/try/player/favicon.ico", 204],
      ["/try/r2/manifest", 200],
    ];

    for (const [pathname, expectedStatus] of publicPaths) {
      const url = `https://launchpad.test${pathname}`;
      const r1 = await worker.fetch(new Request(url, { method: "GET" }), env);
      assert.equal(r1.status, expectedStatus, `${pathname} first status`);
      assert.equal(r1.headers.get("x-id-edge-cache"), "MISS", `${pathname} first should MISS`);
      assert.match(r1.headers.get("server-timing") ?? "", SERVER_TIMING_COMPUTE_RE, `${pathname} first Server-Timing`);
      assert.match(r1.headers.get("cache-control") ?? "", /^public,/, `${pathname} public Cache-Control`);
      const body1 = expectedStatus === 204 ? "" : await r1.text();

      const r2 = await worker.fetch(new Request(url, { method: "GET" }), env);
      assert.equal(r2.status, expectedStatus, `${pathname} second status`);
      assert.equal(r2.headers.get("x-id-edge-cache"), "HIT", `${pathname} second should HIT`);
      assert.match(r2.headers.get("server-timing") ?? "", SERVER_TIMING_COMPUTE_RE, `${pathname} second Server-Timing`);
      const body2 = expectedStatus === 204 ? "" : await r2.text();
      assert.equal(body2, body1, `${pathname} body preserved across cache HIT`);
    }

    assert.equal(cache.stats.puts, 5);
    assert.equal(cache.stats.matches, 10);
  });
});

test("oracle: public cabinet code and shared registries revalidate together on GET and HEAD", async () => {
  const { default: worker } = await loadPublicWorker();
  const env = makeFakeEnv({
    STARTER: {
      async fetch(request) {
        const path = new URL(request.url).pathname;
        const type = path.endsWith(".json") ? "application/json" : "text/javascript";
        return new Response(request.method === "HEAD" ? null : path, { headers: { "content-type": type } });
      },
    },
  });
  for (const method of ["GET", "HEAD"]) {
    for (const [path, policy] of [
      ["/try/system/system.mjs", "no-cache"],
      ["/try/platforms/system-registry.mjs", "no-cache"],
      ["/try/src/board-specs.mjs", "no-cache"],
      ["/try/src/vendored-cartridges.json", "no-cache"],
      ["/try/src/other.json", "public, max-age=300, stale-while-revalidate=86400"],
    ]) {
      const response = await worker.fetch(new Request("https://launchpad.test" + path, { method }), env);
      assert.equal(response.status, 200, path);
      assert.equal(response.headers.get("cache-control"), policy, method + " " + path);
      assert.equal(await response.text(), method === "HEAD" ? "" : path);
    }
  }
});

test("oracle: /version cache key is version-scoped so a new deploy never serves stale version", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  const cache = createFakeCache();

  await withFakeCaches(cache, async () => {
    const r1 = await worker.fetch(new Request("https://launchpad.test/version"), makeFakeEnv({ VERSION: "v1" }));
    assert.equal(r1.headers.get("x-id-edge-cache"), "MISS");
    assert.deepEqual(await r1.json(), { version: "v1" });

    const r2 = await worker.fetch(new Request("https://launchpad.test/version"), makeFakeEnv({ VERSION: "v1" }));
    assert.equal(r2.headers.get("x-id-edge-cache"), "HIT");
    assert.deepEqual(await r2.json(), { version: "v1" });

    const r3 = await worker.fetch(new Request("https://launchpad.test/version"), makeFakeEnv({ VERSION: "v2" }));
    assert.equal(r3.headers.get("x-id-edge-cache"), "MISS");
    assert.deepEqual(await r3.json(), { version: "v2" });
  });
});

test("oracle: strict BYPASS on Cookie, Authorization, Range, query params, and non-GET methods", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  const cache = createFakeCache();
  const env = makeFakeEnv();

  await withFakeCaches(cache, async () => {
    const bypassCases = [
      ["Cookie", new Request("https://launchpad.test/version", { headers: { cookie: "a=b" } })],
      ["Authorization", new Request("https://launchpad.test/version", { headers: { authorization: "Bearer tok" } })],
      ["Range", new Request("https://launchpad.test/try/r2/manifest", { headers: { range: "bytes=0-10" } })],
      ["query param", new Request("https://launchpad.test/version?cb=1")],
      ["POST /version", new Request("https://launchpad.test/version", { method: "POST" })],
      ["POST /try/r2/manifest", new Request("https://launchpad.test/try/r2/manifest", { method: "POST" })],
      ["HEAD /favicon.ico", new Request("https://launchpad.test/favicon.ico", { method: "HEAD" })],
      ["POST /favicon.ico", new Request("https://launchpad.test/favicon.ico", { method: "POST" })],
    ];

    for (const [label, req] of bypassCases) {
      const res = await worker.fetch(req, env);
      assert.equal(res.headers.get("x-id-edge-cache"), "BYPASS", `${label} must BYPASS`);
      assert.match(res.headers.get("server-timing") ?? "", SERVER_TIMING_COMPUTE_RE, `${label} must include Server-Timing`);
    }

    assert.equal(cache.stats.matches, 0, "bypassed requests must not call cache.match");
    assert.equal(cache.stats.puts, 0, "bypassed requests must not call cache.put");
  });
});

test("oracle: withPublicEdgeCache refuses to store Set-Cookie, Vary: Cookie/Auth/*, private/no-store, or non-200/204 responses", async () => {
  const mod = await loadPublicWorker();
  const cache = createFakeCache();
  const url = new URL("https://launchpad.test/version");
  const req = new Request(url.href, { method: "GET" });

  await withFakeCaches(cache, async () => {
    const uncacheableResponses = [
      ["Set-Cookie", () => new Response("ok", { status: 200, headers: { "set-cookie": "sid=1; HttpOnly" } })],
      ["Vary: Cookie", () => new Response("ok", { status: 200, headers: { vary: "Cookie" } })],
      ["Vary: Authorization", () => new Response("ok", { status: 200, headers: { vary: "Accept-Encoding, Authorization" } })],
      ["Vary: *", () => new Response("ok", { status: 200, headers: { vary: "*" } })],
      ["Cache-Control: private", () => new Response("ok", { status: 200, headers: { "cache-control": "private, max-age=60" } })],
      ["Cache-Control: no-store", () => new Response("ok", { status: 200, headers: { "cache-control": "no-store" } })],
      ["Cache-Control: no-cache", () => new Response("ok", { status: 200, headers: { "cache-control": "no-cache" } })],
      ["status 404", () => new Response("nope", { status: 404 })],
      ["status 500", () => new Response("err", { status: 500 })],
      ["status 302", () => new Response(null, { status: 302, headers: { location: "/x" } })],
    ];

    for (const [label, producer] of uncacheableResponses) {
      const out = await mod.withPublicEdgeCache(req, url, producer);
      assert.equal(out.status, "BYPASS", `${label} must report BYPASS`);
    }

    assert.equal(cache.stats.puts, 0, "uncacheable responses must never be stored in cache");
  });
});

test("oracle: dynamic routes never touch cache; catalog routes report a separate round-trip timing", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  const cache = createFakeCache();
  const env = makeFakeEnv();

  const prevRewriter = Object.getOwnPropertyDescriptor(globalThis, "HTMLRewriter");
  Object.defineProperty(globalThis, "HTMLRewriter", {
    configurable: true,
    writable: true,
    value: class FakeHTMLRewriter {
      on() {
        return this;
      }
      transform(res) {
        return res;
      }
    },
  });
  try {
    await withFakeCaches(cache, async () => {
      const cases = [
        ["/try/runs?limit=1", null],
        ["/try/league/api?scope=midway", /upstream;dur=4\.50/],
        ["/try/store/api", /upstream;dur=4\.50/],
        ["/try/super/", /assets;dur=2\.10/],
        ["/try/player/", /assets;dur=2\.10/],
      ];

      for (const [pathAndQuery, expectedExisting] of cases) {
        const res = await worker.fetch(new Request(`https://launchpad.test${pathAndQuery}`), env);
        assert.equal(res.headers.get("x-id-edge-cache"), null, `${pathAndQuery} must not emit x-id-edge-cache`);
        const st = res.headers.get("server-timing") ?? "";
        assert.match(st, SERVER_TIMING_COMPUTE_RE, `${pathAndQuery} must include compute;dur=...`);
        const catalog = pathAndQuery.startsWith("/try/league/api") || pathAndQuery === "/try/store/api";
        const timings = st.split(",").map((entry) => entry.trim());
        const catalogEntries = timings.filter((entry) => entry.startsWith("catalog;"));
        assert.equal(catalogEntries.length, catalog ? 1 : 0, `${pathAndQuery} catalog timing count`);
        if (catalog) {
          assert.match(catalogEntries[0], /^catalog;dur=\d+\.\d{2}$/);
          assert.equal(res.headers.get("cache-control"), "private, no-store");
        }
        if (expectedExisting) {
          assert.match(st, expectedExisting, `${pathAndQuery} must preserve existing Server-Timing token`);
        }
      }

      assert.equal(cache.stats.matches, 0, "dynamic routes must never call cache.match");
      assert.equal(cache.stats.puts, 0, "dynamic routes must never call cache.put");
    });
  } finally {
    if (prevRewriter) {
      Object.defineProperty(globalThis, "HTMLRewriter", prevRewriter);
    } else {
      delete globalThis.HTMLRewriter;
    }
  }
});

test("oracle: catalog timing preserves immutable redirects and null-body responses", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  for (const original of [
    Response.redirect("https://launchpad.test/try/store/", 302),
    new Response(null, { status: 304, headers: { "cache-control": "private, no-store", "server-timing": "upstream;dur=4.50" } }),
  ]) {
    const env = makeFakeEnv({
      STORE: { idFromName: (name) => name, get: () => ({ fetch: async () => original }) },
    });
    const response = await worker.fetch(new Request("https://launchpad.test/try/store/api"), env);
    assert.equal(response.status, original.status);
    assert.equal(response.body, null);
    assert.equal(response.headers.get("location"), original.headers.get("location"));
    assert.equal(response.headers.get("cache-control"), original.headers.get("cache-control"));
    assert.equal(response.headers.get("x-id-edge-cache"), null);
    const timing = response.headers.get("server-timing") ?? "";
    assert.match(timing, SERVER_TIMING_COMPUTE_RE);
    assert.match(timing, /(?:^|,\s*)catalog;dur=\d+\.\d{2}(?:,|$)/);
    if (original.status === 304) assert.match(timing, /upstream;dur=4\.50/);
  }
});

test("oracle: graceful fail-open when caches.default is absent or throws", async () => {
  const mod = await loadPublicWorker();
  const worker = mod.default;
  const env = makeFakeEnv();

  await withFakeCaches(undefined, async () => {
    const r = await worker.fetch(new Request("https://launchpad.test/version"), env);
    assert.equal(r.status, 200);
    assert.equal(r.headers.get("x-id-edge-cache"), "BYPASS");
    assert.match(r.headers.get("server-timing") ?? "", SERVER_TIMING_COMPUTE_RE);
    assert.deepEqual(await r.json(), { version: env.VERSION });

    const fav = await worker.fetch(new Request("https://launchpad.test/favicon.ico"), env);
    assert.equal(fav.status, 204);
    assert.equal(fav.headers.get("x-id-edge-cache"), "BYPASS");
  });

  const throwingCache = {
    async match() {
      throw new Error("cache match unavailable");
    },
    async put() {
      throw new Error("cache put unavailable");
    },
  };
  await withFakeCaches(throwingCache, async () => {
    const r = await worker.fetch(new Request("https://launchpad.test/try/r2/manifest"), env);
    assert.equal(r.status, 200);
    assert.equal(r.headers.get("x-id-edge-cache"), "MISS");
    assert.match(r.headers.get("server-timing") ?? "", SERVER_TIMING_COMPUTE_RE);
    const body = await r.json();
    assert.equal(body.version, "id.r2-cdn/v1");
  });
});

test("real Launchpad run-list request carries Worker, actor and D1 measurements together", async t => {
  const { worker, origin, signIn } = await import("./launchpad-fixture.mjs");
  const mf = await worker(t);
  const url = origin + "/try/runs?limit=1";
  const anonymous = await mf.dispatchFetch(url);
  assert.equal(anonymous.status, 200);
  assert.deepEqual((await anonymous.json()).items, []);
  const direct = anonymous.headers.get("server-timing");
  assert.match(direct, SERVER_TIMING_COMPUTE_RE);
  assert.match(direct, /id-d1;dur=/);
  assert.doesNotMatch(direct, /id-do|catalog/);
  const { cookie } = await signIn(mf);
  const result = await mf.dispatchFetch(url, { headers: { cookie } });
  assert.equal(result.status, 200);
  assert.deepEqual((await result.json()).items, []);
  const entries = result.headers.get("server-timing").split(",").map(part => part.trim());
  for (const name of ["compute", "catalog", "id-do", "id-d1"]) {
    const tokens = entries.filter(entry => entry.startsWith(name + ";dur="));
    assert.equal(tokens.length, 1, name + " " + entries);
    assert.ok(Number.isFinite(Number(tokens[0].split("=")[1])));
  }
  assert.equal(entries.some(item => /queue|actor=|owner=|limit=/.test(item)), false);
  const version = await mf.dispatchFetch(origin + "/version");
  assert.doesNotMatch(version.headers.get("server-timing"), /id-do|id-d1|catalog/);
});

test("queue residence uses only broker timestamps and returns bounded aggregates", async () => {
  const { observedQueueAge } = await loadPublicWorker();
  const batch = [
    { timestamp: new Date(20), body: { enqueuedAt: 1, owner: "private" } },
    { timestamp: new Date(10) },
    { timestamp: new Date(101) },
    { timestamp: new Date(NaN) },
    { body: { enqueuedAt: 10 } },
  ];
  assert.deepEqual(observedQueueAge(batch, 100), { count: 2, queueMeanMs: 85, queueMaxMs: 90 });
  assert.deepEqual(observedQueueAge([], 100), { count: 0, queueMeanMs: null, queueMaxMs: null });
});

test("broker delivery records the observed queue residence and commits the D1 projection", { timeout: 45000 }, async t => {
  const { createRequire } = await import("node:module");
  const { enqueueAsyncJob } = await import("../src/queues.mjs");
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const release = "ed".repeat(20);
  // Only the log sink is replaced. Miniflare creates the Queue, dispatches
  // its own timestamped MessageBatch and runs the real D1-backed handler.
  const { outputFiles } = await build({
    stdin: {
      resolveDir: new URL("../src/", import.meta.url).pathname,
      contents: `
        import launchpad from "./public.ts";
        export default {
          async queue(batch, env) {
            const info = console.info;
            const samples = [];
            console.info = (name, data) => {
              if (name === "id.queue.timing/v1") samples.push(data);
            };
            try {
              await launchpad.queue(batch, env);
            } finally {
              console.info = info;
            }
            const response = await env.OBSERVE.fetch("https://observation.invalid/", {
              method: "POST", body: JSON.stringify(samples),
            });
            await response.text();
          },
        };
      `,
    },
    format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const observed = Promise.withResolvers();
  const synthetic = Promise.withResolvers();
  let deliveries = 0;
  const options = {
    host: "127.0.0.1", port: 0, cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "queue.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      bindings: { VERSION: release },
      queueProducers: { SUPER_JOBS: "id-super-jobs", SUPER_JOBS_DLQ: "id-super-jobs-dlq" },
      r2Buckets: { PACKAGES: "test-releases" },
      queueConsumers: { "id-super-jobs": { maxBatchSize: 1, maxBatchTimeout: 1, maxRetries: 0 } },
      d1Databases: { GRAPH: "test-graph" },
      outboundService: () => new Response(null, { status: 403 }),
      serviceBindings: {
        async OBSERVE(request) {
          (++deliveries === 1 ? synthetic : observed).resolve(await request.json());
          return new Response("recorded");
        },
      },
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const queue = await mf.getQueueProducer("SUPER_JOBS");
  const db = await mf.getD1Database("GRAPH");
  const bucket = await mf.getR2Bucket("PACKAGES");
  const { PROBE, PROBE_KEY } = await import("../src/queue-probe.mjs");
  const probe = { version: PROBE, release, nonce: "ab".repeat(16) };
  const first = setTimeout(() => synthetic.reject(new Error("missing probe delivery")), 15000);
  t.after(() => clearTimeout(first));
  await queue.send(probe, { contentType: "json" });
  const [timing] = await synthetic.promise;
  const probeReceipt = await (await bucket.get(PROBE_KEY))?.json();
  assert.equal(timing.count, 1);
  assert.ok(Number.isSafeInteger(timing.queueMeanMs) && timing.queueMeanMs >= 0);
  assert.deepEqual(probeReceipt, { ...probe, queueMs: timing.queueMeanMs });
  assert.equal(await db.prepare("SELECT name FROM sqlite_master WHERE name LIKE 'queue_%'").first(), null);
  console.log("Isolated queue probe, no D1 side effects", timing.queueMeanMs, "ms");

  const started = Date.now();
  const result = await enqueueAsyncJob({ SUPER_JOBS: queue }, "index_projection", {
    entityId: "test-cartridge", projectionKind: "metadata", data: { private: "never log this" },
  }, { enqueuedAt: 1, dedupKey: "test-projection" });
  assert.equal(result.queued, true);
  const timer = setTimeout(() => observed.reject(new Error("missing queue observation")), 20000);
  t.after(() => clearTimeout(timer));
  const samples = await observed.promise;
  assert.equal(samples.length, 1);
  const [sample] = samples;
  assert.deepEqual(Object.keys(sample).sort(), ["count", "processingMs", "queueMaxMs", "queueMeanMs", "release"]);
  assert.equal(sample.release, release);
  assert.equal(sample.count, 1);
  assert.equal(sample.queueMaxMs, sample.queueMeanMs);
  for (const value of [sample.queueMeanMs, sample.processingMs]) {
    assert.ok(Number.isFinite(value) && value >= 0 && value <= Date.now() - started + 1000);
  }
  const row = await db.prepare("SELECT projection_kind FROM queue_projections WHERE entity_id = ?")
    .bind("test-cartridge").first();
  assert.equal(row?.projection_kind, "metadata");
  const receipt = await db.prepare("SELECT kind FROM queue_receipts WHERE dedup_key = ?")
    .bind("test-projection").first();
  assert.equal(receipt?.kind, "index_projection");
  console.log("Isolated workerd queue sample", sample);
});
