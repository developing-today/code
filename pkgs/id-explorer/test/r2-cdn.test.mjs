// Tests for S4.12 R2 custom domain manifest, signed private URLs, CDN cache
// headers, immutable digest-pinned public run delivery, and wrangler.launchpad.jsonc.
// Executes the genuine bundled pkgs/id-explorer/src/public.ts module (no duplicated logic).
import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { build } from "esbuild";

function stripJsonc(input) {
  let out = "";
  let inString = false;
  let escaped = false;
  let inLine = false;
  let inBlock = false;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i];
    const next = input[i + 1];
    if (inLine) {
      if (ch === "\n") { inLine = false; out += ch; }
      continue;
    }
    if (inBlock) {
      if (ch === "*" && next === "/") { inBlock = false; i++; }
      else if (ch === "\n") { out += ch; }
      continue;
    }
    if (inString) {
      out += ch;
      if (escaped) { escaped = false; }
      else if (ch === "\\") { escaped = true; }
      else if (ch === "\"") { inString = false; }
      continue;
    }
    if (ch === "\"") { inString = true; out += ch; continue; }
    if (ch === "/" && next === "/") { inLine = true; i++; continue; }
    if (ch === "/" && next === "*") { inBlock = true; i++; continue; }
    out += ch;
  }
  if (inString || inBlock) {
    throw new SyntaxError("Unterminated string or block comment in JSONC");
  }
  let clean = "";
  inString = false;
  escaped = false;
  for (let i = 0; i < out.length; i++) {
    const ch = out[i];
    if (inString) {
      clean += ch;
      if (escaped) { escaped = false; }
      else if (ch === "\\") { escaped = true; }
      else if (ch === "\"") { inString = false; }
      continue;
    }
    if (ch === "\"") { inString = true; clean += ch; continue; }
    if (ch === ",") {
      let j = i + 1;
      while (j < out.length && /\s/.test(out[j])) j++;
      if (out[j] === "}" || out[j] === "]") continue;
    }
    clean += ch;
  }
  return clean;
}

function walkFiles(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) walkFiles(full, out);
    else out.push(full);
  }
  return out;
}

let tempBundleDir = null;
async function loadPublicWorker() {
  const { outputFiles } = await build({
    entryPoints: [new URL("../src/public.ts", import.meta.url).pathname],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  tempBundleDir = mkdtempSync(join(tmpdir(), "r2-cdn-worker-"));
  const file = join(tempBundleDir, "public.mjs");
  writeFileSync(file, outputFiles[0].text, "utf8");
  return import("file://" + file);
}
test.after(() => {
  if (tempBundleDir) rmSync(tempBundleDir, { recursive: true, force: true });
});

async function sha256Hex(bytes) {
  const view = typeof bytes === "string" ? new TextEncoder().encode(bytes) : bytes;
  const digest = await crypto.subtle.digest("SHA-256", view);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function makeFakeR2(initial = {}) {
  const map = new Map(Object.entries(initial).map(([k, v]) => [k, typeof v === "string" ? new TextEncoder().encode(v) : v]));
  const stats = { getCalls: 0, headCalls: 0 };
  return {
    stats,
    async head(key) {
      stats.headCalls++;
      if (!map.has(key)) return null;
      return { size: map.get(key).byteLength };
    },
    async get(key) {
      stats.getCalls++;
      if (!map.has(key)) return null;
      const bytes = map.get(key);
      return {
        body: new ReadableStream({
          start(controller) {
            controller.enqueue(bytes);
            controller.close();
          },
        }),
        size: bytes.byteLength,
        async arrayBuffer() {
          return bytes.slice().buffer;
        },
      };
    },
  };
}

function makeFakeStoreForRun(owner, runId, bundlePayload) {
  return {
    idFromName(name) {
      return { toString: () => name };
    },
    get() {
      return {
        async fetch() {
          return Response.json(bundlePayload, { status: 200 });
        },
      };
    },
  };
}

function makeD1ForPublicRuns(db) {
  return {
    prepare(query) {
      let args = [];
      const stmt = {
        bind(...params) {
          args = params;
          return stmt;
        },
        async first() {
          return db.prepare(query).get(...args) ?? null;
        },
        async all() {
          return { results: db.prepare(query).all(...args) };
        },
        async run() {
          db.prepare(query).run(...args);
          return { success: true };
        },
      };
      return stmt;
    },
    async batch(stmts) {
      const results = [];
      for (const s of stmts) results.push(await s.run());
      return results;
    },
  };
}

const workerModPromise = loadPublicWorker();

test("ORA-R2-NO-DEV-URL: configs and src contain zero r2.dev URLs and manifest rejects r2.dev", async () => {
  const { buildR2CdnManifest } = await workerModPromise;
  const repoRoot = new URL("../../..", import.meta.url).pathname;

  for (const rel of ["pkgs/id-explorer/wrangler.launchpad.jsonc", "pkgs/id-explorer/wrangler.jsonc"]) {
    const cfg = JSON.parse(stripJsonc(readFileSync(join(repoRoot, rel), "utf8")));
    assert.equal(/r2\.dev/i.test(JSON.stringify(cfg)), false, `${rel} must not contain r2.dev`);
  }
  for (const rel of ["pkgs/id/hosted-worker/wrangler.toml", "pkgs/id/hosted-worker/wrangler.test.toml"]) {
    const activeLines = readFileSync(join(repoRoot, rel), "utf8")
      .split("\n")
      .filter((line) => !/^\s*#/.test(line))
      .join("\n");
    assert.equal(/r2\.dev/i.test(activeLines), false, `${rel} must not contain active r2.dev`);
  }

  for (const srcRel of ["pkgs/id-explorer/src", "pkgs/id/hosted-worker/src"]) {
    for (const file of walkFiles(join(repoRoot, srcRel))) {
      if (!/\.(?:ts|mjs|js)$/.test(file)) continue;
      const src = readFileSync(file, "utf8");
      assert.equal(
        /https?:\/\/[^\s"'`]*r2\.dev/i.test(src),
        false,
        `${file} must not contain an r2.dev URL`,
      );
    }
  }

  assert.throws(
    () => buildR2CdnManifest({ ASSET_CDN_BASE_URL: "https://pub-deadbeef1234.r2.dev" }),
    (err) => err?.code === "r2_dev_forbidden",
  );
  assert.throws(
    () => buildR2CdnManifest({ ASSET_CDN_BASE_URL: "https://r2.dev/assets" }),
    (err) => err?.code === "r2_dev_forbidden",
  );
  assert.throws(
    () => buildR2CdnManifest({ ASSET_CDN_BASE_URL: "http://assets.example.com" }),
    (err) => err?.code === "invalid_cdn_base_url",
  );
});

test("ORA-R2-SIGNED-URL: mint/verify enforces HMAC binding, TTL bounds, constant-time checks, and traversal rejection", async () => {
  const { default: worker, mintSignedR2Url, verifySignedR2Request } = await workerModPromise;
  const secret = "test-signing-secret-0123456789abcdef";
  const now = 1_766_100_000;
  const blobKey = "public/v1/content/raw-blake3-256." + "a".repeat(64);
  const privBlobKey = `launchpad-private/v1/${"1".repeat(64)}/12345678-1234-1234-1234-123456789abc`;
  const pkgKey = "launchpad/v1/12345678-1234-1234-1234-123456789abc";
  const runKey = `runs/v1/${"2".repeat(64)}/run_abc12345/b-0-${"c".repeat(16)}.json`;

  // Valid mint + verify for GET and HEAD across all allowlisted kinds
  for (const [kind, key] of [
    ["blob", blobKey],
    ["blob", privBlobKey],
    ["package", pkgKey],
    ["run", runKey],
  ]) {
    const minted = await mintSignedR2Url({
      baseUrl: "https://assets.example.com",
      kind,
      key,
      secret,
      ttlSeconds: 300,
      nowSeconds: now,
    });
    const getOk = await verifySignedR2Request(new Request(minted.url, { method: "GET" }), secret, now + 10);
    assert.deepEqual(getOk, { ok: true, kind, key, exp: now + 300 });
    const headOk = await verifySignedR2Request(new Request(minted.url, { method: "HEAD" }), secret, now + 300);
    assert.equal(headOk.ok, true);
    const postDenied = await verifySignedR2Request(new Request(minted.url, { method: "POST" }), secret, now + 1);
    assert.deepEqual(postDenied, { ok: false, status: 405, error: "method_not_allowed" });
  }

  // Tampered sig, wrong kind, wrong key, expired exp, excessive TTL, missing secret, extra query param
  const minted = await mintSignedR2Url({
    baseUrl: "https://assets.example.com",
    kind: "package",
    key: pkgKey,
    secret,
    ttlSeconds: 120,
    nowSeconds: now,
  });
  const flippedHex = minted.sig.endsWith("0") ? minted.sig.slice(0, -1) + "1" : minted.sig.slice(0, -1) + "0";
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url.replace(minted.sig, flippedHex)), secret, now),
    { ok: false, status: 403, error: "invalid_signature" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url.replace("/package/", "/blob/")), secret, now),
    { ok: false, status: 400, error: "invalid_path" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url.replace(pkgKey, "launchpad/v1/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")), secret, now),
    { ok: false, status: 403, error: "invalid_signature" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url), secret, now + 121),
    { ok: false, status: 410, error: "url_expired" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url), secret, now - 4000),
    { ok: false, status: 403, error: "ttl_exceeded" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url), undefined, now),
    { ok: false, status: 503, error: "signed_urls_unconfigured" },
  );
  assert.deepEqual(
    await verifySignedR2Request(new Request(minted.url + "&extra=1"), secret, now),
    { ok: false, status: 403, error: "invalid_signature" },
  );

  // Path traversal & invalid TTL rejected at mint AND verify
  for (const badKey of [
    "launchpad/v1/../../secret",
    "launchpad/v1/%2e%2e/secret",
    "launchpad/v1/abc\\def",
    "launchpad/v1/abc\0def",
    "/launchpad/v1/12345678",
    "launchpad//v1/12345678",
    "runs/v1/../../etc/passwd",
  ]) {
    await assert.rejects(
      () => mintSignedR2Url({ kind: "package", key: badKey, secret, ttlSeconds: 60, nowSeconds: now }),
      (err) => err?.code === "invalid_path",
    );
  }
  await assert.rejects(
    () => mintSignedR2Url({ kind: "package", key: pkgKey, secret, ttlSeconds: 3601, nowSeconds: now }),
    (err) => err?.code === "invalid_ttl",
  );
  await assert.rejects(
    () => mintSignedR2Url({ kind: "package", key: pkgKey, secret, ttlSeconds: 0, nowSeconds: now }),
    (err) => err?.code === "invalid_ttl",
  );

  // Raw unnormalized /../ (bypassing WHATWG new URL normalization) and non-canonical %62 rejected
  for (const rawBadUrl of [
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/../other?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/%2e%2e/other?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a%2fb?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a\\b?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a%00b?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/%62lob/" + blobKey + "?exp=9999999999&sig=" + "a".repeat(64),
  ]) {
    const res = await verifySignedR2Request({ method: "GET", url: rawBadUrl }, secret, now);
    assert.equal(res.ok, false, `Expected reject for ${rawBadUrl}`);
    assert.equal(res.status, 400);
  }

  // End-to-end Worker fetch: unconfigured and whitespace-only secret return 503; valid signed URL serves private, no-store
  const fakeBlobs = makeFakeR2({ [privBlobKey]: "secret-bytes" });
  const envUnconfigured = {
    GRAPH_BLOBS: fakeBlobs,
    PACKAGES: makeFakeR2({ [pkgKey]: "pkg-bytes" }),
  };
  const nowSec = Math.floor(Date.now() / 1000);
  const liveMinted = await mintSignedR2Url({
    baseUrl: "https://id-launchpad.example",
    kind: "blob",
    key: privBlobKey,
    secret,
    ttlSeconds: 300,
    nowSeconds: nowSec,
  });
  const unconfRes = await worker.fetch(new Request(liveMinted.url), envUnconfigured);
  assert.equal(unconfRes.status, 503);
  assert.equal(unconfRes.headers.get("cache-control"), "private, no-store");

  for (const wsSecret of [" ", "   ", "\t\n"]) {
    await assert.rejects(
      () => mintSignedR2Url({ kind: "blob", key: privBlobKey, secret: wsSecret, ttlSeconds: 60, nowSeconds: nowSec }),
      (err) => err?.code === "signed_urls_unconfigured",
    );
    assert.deepEqual(await verifySignedR2Request(new Request(liveMinted.url), wsSecret, nowSec), {
      ok: false,
      status: 503,
      error: "signed_urls_unconfigured",
    });
    const wsRes = await worker.fetch(new Request(liveMinted.url), {
      ...envUnconfigured,
      R2_SIGNED_URL_SECRET: wsSecret,
    });
    assert.equal(wsRes.status, 503);
  }

  // HEAD /try/r2/signed/... uses bucket.head() and includes attachment disposition
  const headSigned = await worker.fetch(new Request(liveMinted.url, { method: "HEAD" }), {
    ...envUnconfigured,
    R2_SIGNED_URL_SECRET: secret,
  });
  assert.equal(headSigned.status, 200);
  assert.equal(fakeBlobs.stats.headCalls, 1);
  assert.equal(fakeBlobs.stats.getCalls, 0);
  assert.match(headSigned.headers.get("content-disposition") ?? "", /^attachment; filename="/);

  const okRes = await worker.fetch(new Request(liveMinted.url), {
    ...envUnconfigured,
    R2_SIGNED_URL_SECRET: secret,
  });
  assert.equal(okRes.status, 200);
  assert.equal(okRes.headers.get("cache-control"), "private, no-store");
  assert.equal(okRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(okRes.headers.get("content-security-policy"), "default-src 'none'; sandbox");
  assert.equal(okRes.headers.get("referrer-policy"), "no-referrer");
  assert.match(okRes.headers.get("content-disposition") ?? "", /^attachment; filename="/);
  assert.equal(await okRes.text(), "secret-bytes");

  // Chal2 F2/F6 & M2c multipart key regression checks
  const relWs = await mintSignedR2Url({ baseUrl: "   ", kind: "blob", key: blobKey, secret, ttlSeconds: 60, nowSeconds: now });
  assert.equal(relWs.url.startsWith("/try/r2/signed/"), true);
  for (const badBase of ["/\\evil.com", "/\\pub-123.r2.dev", "//evil.com", "/prefix?foo=bar", "/prefix#frag", "https://cdn.example.com?q=1", "https://cdn.example.com#frag"]) {
    await assert.rejects(
      () => mintSignedR2Url({ baseUrl: badBase, kind: "blob", key: blobKey, secret, ttlSeconds: 60, nowSeconds: now }),
      (err) => err?.code === "invalid_cdn_base_url",
      `Expected invalid_cdn_base_url for ${badBase}`,
    );
  }
  await assert.rejects(
    () => mintSignedR2Url({ kind: "blob", key: blobKey, secret, ttlSeconds: null, nowSeconds: now }),
    (err) => err?.code === "invalid_ttl",
  );
  await assert.rejects(
    () => mintSignedR2Url({ kind: "blob", key: blobKey, secret, ttlSeconds: 1, nowSeconds: 999_999_999_999 }),
    (err) => err?.code === "invalid_now",
  );
  const mpKey = "public/v1/mp-12345678-1234-1234-1234-123456789abc";
  const mpMinted = await mintSignedR2Url({ kind: "blob", key: mpKey, secret, ttlSeconds: 60, nowSeconds: now });
  assert.equal(mpMinted.key, mpKey);
});

test("ORA-R2-CACHE-HEADERS: manifest, immutable digest-pinned public run (+304/+409/private-refusal), and private headers", async () => {
  const { default: worker } = await workerModPromise;
  const db = new DatabaseSync(":memory:");
  const owner = "u-" + "a".repeat(64);
  const runId = "run_public_0001";
  const privateRunId = "run_priv_0001";

  const bundlePayload = {
    row: { public_graph: 1 },
    header: { format: "id.run/v1", runId, appId: "rally", seed: "42", startedAt: 1000 },
    frames: [{ seq: 0, kind: "start" }],
    summary: { ticks: 1, status: "ended" },
  };
  const expectedJson = JSON.stringify({
    format: "id.run/v1",
    owner,
    header: bundlePayload.header,
    frames: bundlePayload.frames,
    summary: bundlePayload.summary,
  });
  const expectedDigest = await sha256Hex(expectedJson);

  db.exec(`
    CREATE TABLE runs_public (
      run_id TEXT PRIMARY KEY, owner TEXT NOT NULL, app_id TEXT NOT NULL, app_version TEXT NOT NULL,
      build_sha256 TEXT NOT NULL, mode_root TEXT NOT NULL, world_id TEXT, cabinet_id TEXT, instance_id TEXT,
      seed TEXT NOT NULL, settings_hash TEXT NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER,
      status TEXT NOT NULL, frame_count INTEGER NOT NULL, total_bytes INTEGER NOT NULL, ticks INTEGER NOT NULL,
      rounds INTEGER NOT NULL, offline INTEGER NOT NULL, next_tick_assisted INTEGER NOT NULL,
      settings_changed INTEGER NOT NULL, restarted INTEGER NOT NULL, trust TEXT NOT NULL, replayed INTEGER NOT NULL,
      score REAL, metric TEXT, final_state_hash TEXT, graph_action_id TEXT, header_json TEXT NOT NULL, updated_at INTEGER NOT NULL
    )
  `);
  db.prepare(
    `INSERT INTO runs_public VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
  ).run(
    runId, owner, "rally", "1.0.0", "0".repeat(64), "classic", null, null, null, "42", "1".repeat(64),
    1000, 2000, "ended", 1, 10, 1, 1, 0, 0, 0, 0, "verified", 1, 100, "points", null, null, "{}", 2000,
  );

  const env = {
    GRAPH: makeD1ForPublicRuns(db),
    STORE: makeFakeStoreForRun(owner, runId, bundlePayload),
    GRAPH_BLOBS: makeFakeR2(),
    PACKAGES: makeFakeR2(),
    ASSET_CDN_BASE_URL: "https://assets.developing-today.example",
    R2_SIGNED_URL_SECRET: "secret-123456",
  };

  // Manifest endpoint
  const manifestRes = await worker.fetch(new Request("https://id-launchpad.example/try/r2/manifest"), env);
  assert.equal(manifestRes.status, 200);
  assert.equal(manifestRes.headers.get("cache-control"), "public, max-age=300, stale-while-revalidate=86400");
  assert.equal(manifestRes.headers.get("x-content-type-options"), "nosniff");
  const manifest = await manifestRes.json();
  assert.equal(manifest.version, "id.r2-cdn/v1");
  assert.equal(manifest.r2DevAllowed, false);
  assert.equal(manifest.cdnBaseUrl, "https://assets.developing-today.example");
  assert.equal(manifest.customDomainConfigured, true);
  assert.equal(manifest.signedUrlsConfigured, true);

  // Manifest fails closed if configured with r2.dev
  const badManifestRes = await worker.fetch(new Request("https://id-launchpad.example/try/r2/manifest"), {
    ...env,
    ASSET_CDN_BASE_URL: "https://pub-123.r2.dev",
  });
  assert.equal(badManifestRes.status, 500);
  assert.equal((await badManifestRes.json()).error, "r2_dev_forbidden");

  // Digest-pinned public run: 200 with revocable 300s must-revalidate + ETag
  const pubRunUrl = `https://id-launchpad.example/try/r2/public/run/${runId}?digest=${expectedDigest}`;
  const runRes = await worker.fetch(new Request(pubRunUrl), env);
  assert.equal(runRes.status, 200);
  assert.equal(runRes.headers.get("cache-control"), "public, max-age=300, must-revalidate");
  assert.equal(runRes.headers.get("etag"), `"sha256-${expectedDigest}"`);
  assert.equal(runRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(runRes.headers.get("access-control-allow-origin"), "*");
  assert.equal(await runRes.text(), expectedJson);

  // HEAD request returns matching headers with empty body
  const headRes = await worker.fetch(new Request(pubRunUrl, { method: "HEAD" }), env);
  assert.equal(headRes.status, 200);
  assert.equal(headRes.headers.get("etag"), `"sha256-${expectedDigest}"`);
  assert.equal((await headRes.arrayBuffer()).byteLength, 0);

  // Conditional GET returns 304 Not Modified without payload headers
  const notMod = await worker.fetch(
    new Request(pubRunUrl, { headers: { "if-none-match": `"sha256-${expectedDigest}"` } }),
    env,
  );
  assert.equal(notMod.status, 304);
  assert.equal(notMod.headers.get("content-length"), null);
  assert.equal(notMod.headers.get("content-type"), null);
  assert.equal((await notMod.arrayBuffer()).byteLength, 0);

  // Wrong digest returns 409 digest_mismatch
  const badDigestRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/r2/public/run/${runId}?digest=${"0".repeat(64)}`),
    env,
  );
  assert.equal(badDigestRes.status, 409);
  assert.equal((await badDigestRes.json()).error, "digest_mismatch");

  // Private/non-public run refused with 404 (not in runs_public)
  const privRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/r2/public/run/${privateRunId}?digest=${expectedDigest}`),
    env,
  );
  assert.equal(privRes.status, 404);
  assert.equal(privRes.headers.get("cache-control"), "private, no-store");
  db.close();
});

test("ORA-CONFIG-JSONC: wrangler.launchpad.jsonc stays valid JSONC with exact provisioned queues and no extra KV or routes", () => {
  const raw = readFileSync(new URL("../wrangler.launchpad.jsonc", import.meta.url), "utf8");
  const cfg = JSON.parse(stripJsonc(raw));

  assert.equal(cfg.name, "id-launchpad");
  assert.equal(cfg.main, "src/realms-release.ts");
  // #36282 provisioned one work queue and its dead-letter queue. Compare
  // the full block so unexpected producers, consumers and options fail too.
  assert.deepEqual(cfg.queues, {
    producers: [
      { binding: "SUPER_JOBS", queue: "id-super-jobs" },
      { binding: "SUPER_JOBS_DLQ", queue: "id-super-jobs-dlq" },
    ],
    consumers: [{
      queue: "id-super-jobs",
      max_batch_size: 100,
      max_batch_timeout: 5,
      max_retries: 5,
      dead_letter_queue: "id-super-jobs-dlq",
    }],
  });
  assert.equal("kv_namespaces" in cfg, false);
  assert.equal("routes" in cfg, false);

  assert.deepEqual(cfg.d1_databases.map((d) => d.binding), ["GRAPH"]);
  assert.deepEqual(cfg.r2_buckets.map((b) => b.binding), ["GRAPH_BLOBS", "PACKAGES"]);
  assert.deepEqual(
    cfg.durable_objects.bindings.map((b) => b.name),
    ["STORE", "SUPER_WORLD", "LEDGER"],
  );
  assert.deepEqual(cfg.ai, { binding: "AI" });
  assert.ok(Array.isArray(cfg.services), "wrangler.launchpad.jsonc must declare services array");
  assert.deepEqual(
    cfg.services.find((s) => s.binding === "PM_SEARCH_DOOR_SVC"),
    { binding: "PM_SEARCH_DOOR_SVC", service: "pm-search-door", entrypoint: "LaunchpadSearch" },
  );
});

test("ORA-R2-WORKFLOW-JSONC-GUARD: exact deploy workflow lexer resists string-marker bypasses and preserves valid URLs/globs/trailing commas", async () => {
  const { execFileSync } = await import("node:child_process");
  const wf = readFileSync(new URL("../../../.github/workflows/id-explorer-deploy.yml", import.meta.url), "utf8");
  const stepIdx = wf.indexOf("Verify Cloudflare config guardrails");
  assert.ok(stepIdx >= 0, "guardrail step must exist");
  const nodeIdx = wf.indexOf("node --input-type=module -e '", stepIdx);
  assert.ok(nodeIdx >= 0);
  const start = nodeIdx + "node --input-type=module -e '".length;
  const end = wf.indexOf("\n          '\n", start);
  assert.ok(end > start);
  const script = wf
    .slice(start, end)
    .split("\n")
    .map((line) => line.replace(/^ {12}/, ""))
    .join("\n");

  const runGuard = (launchpadContent) => {
    const dir = mkdtempSync(join(tmpdir(), "wf-jsonc-"));
    try {
      writeFileSync(join(dir, "wrangler.launchpad.jsonc"), launchpadContent, "utf8");
      writeFileSync(join(dir, "wrangler.jsonc"), '{"name":"ok"}', "utf8");
      execFileSync(process.execPath, ["--input-type=module", "-e", script], { cwd: dir, stdio: "pipe" });
      return 0;
    } catch (err) {
      return err.status ?? 1;
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  };

  // Negative cases: MUST reject (exit non-zero)
  for (const bad of [
    '{"vars":{"A":"x/*y","ASSET_CDN_BASE_URL":"https://pub-123.r2.dev","C":"z*/w"}}',
    '{"vars":{"A":"https://example.com/*","ASSET_CDN_BASE_URL":"https://pub-123.r2.dev","B":"*/"}}',
    '{"vars":{"A":"a\\"/*b","CDN":"https://pub-123.r2.dev","C":"d*/e"}}',
    '{"name":"ok","a":"http://x","b":"/*","ASSET_CDN_BASE_URL":"https://pub-123.r2.dev","c":"*/"}',
    '{"vars":{"CDN":"https://PUB-123.R2.DEV."}}',
    '{"vars":{"A":"unterminated',
    '{"vars":{"A":"ok"} /* unterminated',
  ]) {
    assert.notEqual(runGuard(bad), 0, `Expected guard rejection for: ${bad}`);
  }

  // Positive cases: MUST allow (exit 0)
  for (const good of [
    '{\n  // https://pub-123.r2.dev\n  /* r2.dev */\n  "vars": {\n    "CDN": "https://cdn.example.com//assets",\n    "NOTE": "a // b",\n    "GLOB1": "a/*b",\n    "GLOB2": "c*/d",\n  },\n}',
  ]) {
    assert.equal(runGuard(good), 0, `Expected guard allow for: ${good}`);
  }
});

test("ORA-R2-FILENAME-AND-QUEUE-E2E: r2CacheHeaders strips control chars; bundled default.queue() handles notify failure, empty env, gc skipped, and cold D1 audit", async () => {
  const { default: worker, r2CacheHeaders, buildR2CdnManifest } = await workerModPromise;
  assert.equal(buildR2CdnManifest({ R2_SIGNED_URL_SECRET: "   " }).signedUrlsConfigured, false);
  const h = new Headers(r2CacheHeaders({ visibility: "private", filename: 'a"\r\nX:1\\b\0\u001fc' }));
  assert.equal(h.get("content-disposition"), 'attachment; filename="a___X:1_b__c"');

  const OWNER = "u-" + "a".repeat(64);
  const mkMsg = (body, attempts = 1) => {
    const actions = [];
    return {
      body,
      attempts,
      actions,
      ack() { actions.push("ack"); },
      retry(opts) { actions.push(["retry", opts]); },
    };
  };

  // 1) Bundled default.queue() with throwing STORE MUST retry notification (not silently ack!)
  const d1db = new DatabaseSync(":memory:");
  const d1 = makeD1ForPublicRuns(d1db);
  const dlq = [];
  const envNotifyFail = {
    GRAPH: d1,
    SUPER_JOBS_DLQ: { async send(r) { dlq.push(r); } },
    STORE: {
      idFromName: (n) => ({ toString: () => n }),
      get: () => ({
        async fetch() {
          throw new Error("STORE DO outage");
        },
      }),
    },
  };
  const mNotify = mkMsg({
    version: "id.queue/v1",
    kind: "notification",
    dedupKey: "e2e-notify-1",
    enqueuedAt: 1_766_100_000_000,
    payload: { actorIds: [OWNER], event: { type: "ping" } },
  });
  const mGcAll = mkMsg({
    version: "id.queue/v1",
    kind: "gc",
    dedupKey: "e2e-gc-all",
    enqueuedAt: 1_766_100_000_000,
    payload: { target: "all" },
  });
  const mColdAudit = mkMsg({
    version: "id.queue/v1",
    kind: "replay_audit",
    dedupKey: "e2e-cold-audit",
    enqueuedAt: 1_766_100_000_000,
    payload: { runId: "run_missing_01" },
  });
  await worker.queue({ messages: [mNotify, mGcAll, mColdAudit] }, envNotifyFail);
  assert.equal(mNotify.actions[0][0], "retry");
  assert.deepEqual(mGcAll.actions, ["ack"]);
  const gcRow = d1db.prepare("SELECT result_json FROM queue_receipts WHERE dedup_key = 'e2e-gc-all'").get();
  assert.deepEqual(JSON.parse(gcRow.result_json).skipped, ["saves", "runs", "packages"]);
  assert.deepEqual(mColdAudit.actions, ["ack"]);
  assert.equal(dlq.length, 1);
  assert.match(dlq[0].error, /not found/i);

  // 2) Bundled default.queue() with empty env MUST retry poison message (no ephemeral memory ack)
  const mPoison = mkMsg({ version: "bad" }, 1);
  await worker.queue({ messages: [mPoison] }, {});
  assert.equal(mPoison.actions[0][0], "retry");
  d1db.close();
});

test("ORA-R2-WAVE2-REGRESSIONS: invisible/control secrets fail closed 503, invalid nowSeconds fails closed 400, Unicode filenames emit RFC 5987 headers", async () => {
  const {
    default: worker,
    buildR2CdnManifest,
    mintSignedR2Url,
    verifySignedR2Request,
    r2CacheHeaders,
  } = await workerModPromise;
  const key = "launchpad-private/v1/owner_123456/11111111-2222-4333-8444-555555555555";
  const bucket = makeFakeR2({ [key]: "TOP_SECRET" });
  const now = 1_766_100_000;

  // G1) All empty, whitespace, invisible format, and control-char secrets fail closed (503)
  for (const badSecret of [
    "",
    " ",
    "\t\n",
    "\r\n",
    "\u00a0",
    "\u2003",
    "\ufeff",
    "\u200b",
    " \u200b ",
    "\u200c",
    "\u200d",
    "\u180e",
    "\u0000",
    "\u0007",
    "\u007f",
    "\u0085",
  ]) {
    assert.equal(buildR2CdnManifest({ R2_SIGNED_URL_SECRET: badSecret }).signedUrlsConfigured, false);
    await assert.rejects(
      () => mintSignedR2Url({ kind: "blob", key, secret: badSecret, ttlSeconds: 60, nowSeconds: now }),
      (err) => err?.status === 503,
    );
    const req = new Request(`https://id-launchpad.example/try/r2/signed/blob/${key}?exp=${now + 60}&sig=${"a".repeat(64)}`);
    const v = await verifySignedR2Request(req, badSecret, now);
    assert.equal(v.ok, false);
    assert.equal(v.status, 503);
    const res = await worker.fetch(req, { R2_SIGNED_URL_SECRET: badSecret, GRAPH_BLOBS: bucket });
    assert.equal(res.status, 503);
  }
  // Valid secret with leading/trailing spaces stays untrimmed and works strictly with exact whitespace
  const paddedSecret = "  valid  ";
  assert.equal(buildR2CdnManifest({ R2_SIGNED_URL_SECRET: paddedSecret }).signedUrlsConfigured, true);
  const minted = await mintSignedR2Url({
    baseUrl: "https://id-launchpad.example",
    kind: "blob",
    key,
    secret: paddedSecret,
    ttlSeconds: 60,
    nowSeconds: now,
  });
  assert.equal((await verifySignedR2Request(new Request(minted.url), paddedSecret, now)).ok, true);
  assert.equal((await verifySignedR2Request(new Request(minted.url), "valid", now)).status, 403);

  // G2) Invalid nowSeconds (NaN, -1, Infinity, -Infinity, 1e13) fail closed 400 invalid_now
  for (const badNow of [NaN, -1, Infinity, -Infinity, 1e13, 1_000_000_000_000, null]) {
    const v = await verifySignedR2Request(new Request(minted.url), paddedSecret, badNow);
    assert.equal(v.ok, false, `nowSeconds=${String(badNow)} must fail closed`);
    assert.equal(v.status, 400);
    assert.equal(v.error, "invalid_now");
  }

  // G3) Non-ASCII/Unicode filenames produce valid Headers with RFC 5987 filename* and ASCII-only fallback
  for (const filename of ["文件.bin", "game😀.bin", "a\u2028b.bin", "café'()*.bin"]) {
    const headersObj = r2CacheHeaders({ visibility: "private", filename });
    const h = new Headers(headersObj);
    const cd = h.get("content-disposition");
    assert.ok(cd, `content-disposition missing for ${filename}`);
    const match = cd.match(/^attachment; filename="([\x20-\x21\x23-\x5b\x5d-\x7e]*)"; filename\*=UTF-8''([A-Za-z0-9%._~-]+)$/);
    assert.ok(match, `unexpected content-disposition for ${filename}: ${cd}`);
    assert.equal(decodeURIComponent(match[2]), filename);
  }
  const loneHeaders = new Headers(r2CacheHeaders({ visibility: "private", filename: "lone\ud800.bin" }));
  assert.equal(loneHeaders.get("content-disposition"), 'attachment; filename="lone_.bin"');
});

test("ORA-R2-H1-SECRET: Default_Ignorable_Code_Point, U+2800, lone surrogates, and C1 controls fail closed 503; BMP sweep has zero leaks", async () => {
  const {
    default: worker,
    buildR2CdnManifest,
    mintSignedR2Url,
    verifySignedR2Request,
  } = await workerModPromise;
  const key = "launchpad-private/v1/owner_123456/11111111-2222-4333-8444-555555555555";
  const bucket = makeFakeR2({ [key]: "TOP_SECRET" });
  const now = Math.floor(Date.now() / 1000);

  const badSecrets = [
    "\u034f",
    "\u115f",
    "\u1160",
    "\u17b4",
    "\u17b5",
    "\u180b",
    "\u180f",
    "\u2065",
    "\u3164",
    "\ufe0f",
    "\uffa0",
    "\ufff0",
    "\u{e0100}",
    "\u2800",
    "\ud800",
    "\udc00",
    "valid\u0085",
    "valid\u0080",
    "valid\u009f",
    "valid\ud800",
    "valid\udc00",
    "\ud800valid",
    "\ud800\ud800",
    "\udc00\ud800",
    "\ud83d\ude00\ud800",
    "\ud83d\ude00\udc00",
    " \u2800 ",
    "\u034f\u200b\ufe0f",
  ];

  for (const badSecret of badSecrets) {
    assert.equal(
      buildR2CdnManifest({ R2_SIGNED_URL_SECRET: badSecret }).signedUrlsConfigured,
      false,
      `manifest must reject ${JSON.stringify(badSecret)}`,
    );
    await assert.rejects(
      () => mintSignedR2Url({ kind: "blob", key, secret: badSecret, ttlSeconds: 60, nowSeconds: now }),
      (err) => err?.status === 503 && err?.code === "signed_urls_unconfigured",
      `mint must reject ${JSON.stringify(badSecret)}`,
    );
    const req = new Request(`https://id-launchpad.example/try/r2/signed/blob/${key}?exp=${now + 60}&sig=${"a".repeat(64)}`);
    assert.deepEqual(await verifySignedR2Request(req, badSecret, now), {
      ok: false,
      status: 503,
      error: "signed_urls_unconfigured",
    });
    const res = await worker.fetch(req, { R2_SIGNED_URL_SECRET: badSecret, GRAPH_BLOBS: bucket });
    assert.equal(res.status, 503, `fetch must return 503 for ${JSON.stringify(badSecret)}`);
  }

  // Full BMP sweep (0x0000..0xFFFF): zero Default_Ignorable_Code_Point / Cc / Cf / Zl / Zp / Zs / U+2800 / lone surrogate single-char secrets pass
  const invisibleRe = /^[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Zs}\p{Default_Ignorable_Code_Point}\u2800]$/u;
  let checked = 0;
  const leaks = [];
  for (let cp = 0; cp <= 0xffff; cp++) {
    const isSurrogate = cp >= 0xd800 && cp <= 0xdfff;
    const ch = String.fromCharCode(cp);
    if (!isSurrogate && !invisibleRe.test(ch)) continue;
    checked++;
    if (buildR2CdnManifest({ R2_SIGNED_URL_SECRET: ch }).signedUrlsConfigured) {
      leaks.push(`U+${cp.toString(16).toUpperCase().padStart(4, "0")}`);
    }
  }
  assert.ok(checked > 2000, `expected BMP sweep to check >2000 code points, got ${checked}`);
  assert.deepEqual(leaks, [], `BMP invisible/control/surrogate secret leaks: ${leaks.join(", ")}`);

  // Untrimmed valid secret keeps exact whitespace semantics (exact=200, trimmed=403)
  const paddedSecret = "  valid  ";
  assert.equal(buildR2CdnManifest({ R2_SIGNED_URL_SECRET: paddedSecret }).signedUrlsConfigured, true);
  const minted = await mintSignedR2Url({
    baseUrl: "https://id-launchpad.example",
    kind: "blob",
    key,
    secret: paddedSecret,
    ttlSeconds: 60,
    nowSeconds: now,
  });
  const exactRes = await worker.fetch(new Request(minted.url), {
    R2_SIGNED_URL_SECRET: paddedSecret,
    GRAPH_BLOBS: bucket,
  });
  assert.equal(exactRes.status, 200);
  assert.equal(await exactRes.text(), "TOP_SECRET");
  const trimmedRes = await worker.fetch(new Request(minted.url), {
    R2_SIGNED_URL_SECRET: "valid",
    GRAPH_BLOBS: bucket,
  });
  assert.equal(trimmedRes.status, 403);

  // Valid astral surrogate pair remains accepted
  const emojiSecret = "valid-😀";
  assert.equal(buildR2CdnManifest({ R2_SIGNED_URL_SECRET: emojiSecret }).signedUrlsConfigured, true);
  const emojiMinted = await mintSignedR2Url({
    baseUrl: "https://id-launchpad.example",
    kind: "blob",
    key,
    secret: emojiSecret,
    ttlSeconds: 60,
    nowSeconds: now,
  });
  const emojiRes = await worker.fetch(new Request(emojiMinted.url), {
    R2_SIGNED_URL_SECRET: emojiSecret,
    GRAPH_BLOBS: bucket,
  });
  assert.equal(emojiRes.status, 200);
  assert.equal(await emojiRes.text(), "TOP_SECRET");
});

test("ORA-R2-WAVE2-POLISH: mintSignedR2Url reads opts.secret once (TOCTOU-safe) and r2CacheHeaders strips C1 controls", async () => {
  const { mintSignedR2Url, r2CacheHeaders } = await workerModPromise;
  const key = "launchpad-private/v1/owner_123456/11111111-2222-4333-8444-555555555555";
  const now = Math.floor(Date.now() / 1000);

  // (c) Hostile getter returns a valid secret on first read and an invalid/different value on any second read.
  let reads = 0;
  const opts = {
    kind: "blob",
    key,
    ttlSeconds: 60,
    nowSeconds: now,
    get secret() {
      reads++;
      return reads === 1 ? "stable-first-secret" : "mutated-second-secret";
    },
  };
  const minted = await mintSignedR2Url(opts);
  assert.equal(reads, 1, "mintSignedR2Url must read opts.secret exactly once");
  const expected = await mintSignedR2Url({
    kind: "blob",
    key,
    secret: "stable-first-secret",
    ttlSeconds: 60,
    nowSeconds: now,
  });
  assert.equal(minted.sig, expected.sig, "signature must match the single captured secret value");

  // (e) C1 controls (\u0080-\u009f) are stripped cleanly (never percent-encoded as %C2%80..%C2%9F in filename*).
  const c1Headers = new Headers(r2CacheHeaders({ visibility: "private", filename: "a\u0080b\u0085c\u009fd.bin" }));
  assert.equal(c1Headers.get("content-disposition"), 'attachment; filename="a_b_c_d.bin"');
  const mixedHeaders = new Headers(r2CacheHeaders({ visibility: "private", filename: "caf\u00e9\u0085.bin" }));
  const cd = mixedHeaders.get("content-disposition");
  assert.equal(cd, 'attachment; filename="caf__.bin"; filename*=UTF-8\'\'caf%C3%A9_.bin');
  assert.doesNotMatch(cd, /%C2%(?:8[0-9A-F]|9[0-9A-F])/i);
});

function makeGraphD1Adapter(sqlite) {
  return {
    prepare(sql) {
      let args = [];
      return {
        sql,
        bind(...values) {
          args = values.map((v) => (v instanceof ArrayBuffer ? new Uint8Array(v) : v));
          return this;
        },
        first() {
          return sqlite.prepare(sql).get(...args) ?? null;
        },
        all() {
          return { results: sqlite.prepare(sql).all(...args) };
        },
        run() {
          const info = sqlite.prepare(sql).run(...args);
          return { meta: { changes: info.changes, last_row_id: info.lastInsertRowid }, results: [] };
        },
      };
    },
    batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const res = stmts.map((s) =>
          s.run ? s.run() : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } },
        );
        sqlite.exec("COMMIT");
        return res;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

function makeStatefulR2() {
  const store = new Map();
  let streamPutCount = 0;
  return {
    store,
    get streamPutCount() {
      return streamPutCount;
    },
    async head(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return { key: k, size: entry.size, checksums: entry.checksums };
    },
    async put(k, data, opts = {}) {
      let bytes;
      if (data instanceof Uint8Array) bytes = new Uint8Array(data);
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else {
        streamPutCount += 1;
        bytes = new Uint8Array(await new Response(data).arrayBuffer());
      }
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) {
        return null;
      }
      const digestBuf = await crypto.subtle.digest("SHA-256", bytes);
      const actualHex = Array.from(new Uint8Array(digestBuf), (b) => b.toString(16).padStart(2, "0")).join("");
      if (opts?.sha256) {
        const expectedHex = Array.from(new Uint8Array(opts.sha256), (b) => b.toString(16).padStart(2, "0")).join("");
        if (actualHex !== expectedHex) throw new Error("SHA-256 mismatch");
      }
      const entry = { bodyBytes: bytes, size: bytes.byteLength, checksums: { sha256: digestBuf } };
      store.set(k, entry);
      return { key: k, size: entry.size, checksums: entry.checksums, etag: actualHex };
    },
    async get(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return {
        size: entry.size,
        checksums: entry.checksums,
        body: new ReadableStream({
          start(c) {
            c.enqueue(entry.bodyBytes);
            c.close();
          },
        }),
        async arrayBuffer() {
          return entry.bodyBytes.slice().buffer;
        },
      };
    },
    async delete(k) {
      store.delete(k);
    },
  };
}

test("ORA-DEPLOY-PROVENANCE-CLI-3352: build-deploy-provenance.mjs enforces #3352 arg contract and emits deterministic id.graph-pack/v2", async (t) => {
  const { spawnSync } = await import("node:child_process");
  const scriptPath = new URL("../scripts/build-deploy-provenance.mjs", import.meta.url).pathname;
  const dir = mkdtempSync(join(tmpdir(), "deploy-prov-cli-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));

  const runCli = (args) =>
    spawnSync(process.execPath, [scriptPath, ...args], { encoding: "utf8" });

  // --help exits 0
  const helpRes = runCli(["--help"]);
  assert.equal(helpRes.status, 0);
  assert.match(helpRes.stdout, /--commit <40-hex-sha>/);
  assert.match(helpRes.stdout, /--dt-repo-url <https-url>/);

  // Bad flags / positionals / values MUST exit 2 and name the offending argument on stderr
  const badCases = [
    [["--unknown-flag"], "--unknown-flag"],
    [["stray-pos"], "stray-pos"],
    [["--commit"], "--commit"],
    [["--commit", "not-a-sha", "--dt-repo-url", "https://git.security.cab/developing-today/code.git", "--out-pack", join(dir, "a.pack"), "--out-json", join(dir, "a.json")], "--commit"],
    [["--commit=" + "a".repeat(40), "--dt-repo-url=http://git.security.cab/developing-today/code.git", "--out-pack=" + join(dir, "a.pack"), "--out-json=" + join(dir, "a.json")], "--dt-repo-url"],
    [["--commit=" + "a".repeat(40), "--dt-repo-url=https://git.security.cab/developing-today/code.git", "--out-pack=" + join(dir, "a.pack"), "--out-json=" + join(dir, "a.json"), "--deployed-at=not-a-date"], "--deployed-at"],
    [["--commit=" + "a".repeat(40), "--commit=" + "a".repeat(40), "--dt-repo-url=https://git.security.cab/developing-today/code.git", "--out-pack=" + join(dir, "a.pack"), "--out-json=" + join(dir, "a.json")], "--commit"],
    [["--commit=" + "a".repeat(40), "--dt-repo-url=https://git.security.cab/developing-today/code.git", "--out-pack=" + join(dir, "a.pack")], "--out-json"],
  ];
  for (const [args, expectedToken] of badCases) {
    const res = runCli(args);
    assert.equal(res.status, 2, `Expected exit 2 for ${args.join(" ")}, got ${res.status} (${res.stderr})`);
    assert.ok(res.stderr.includes(expectedToken), `stderr must name "${expectedToken}", got: ${res.stderr}`);
  }

  // Defect #5 regressions: raw URL dot-segment traversal (before new URL normalization)
  // and flag-like missing option values MUST exit 2 BEFORE any file I/O (zero files written).
  const badCwd = mkdtempSync(join(tmpdir(), "deploy-prov-cli-bad-"));
  t.after(() => rmSync(badCwd, { recursive: true, force: true }));
  const validSha = "a".repeat(40);
  const validUrl = "https://git.security.cab/developing-today/code.git";
  const defect5Cases = [
    [
      [`--commit=${validSha}`, "--dt-repo-url=https://git.security.cab/evil/../developing-today/code.git", `--out-pack=${join(badCwd, "p1.pack")}`, `--out-json=${join(badCwd, "p1.json")}`],
      ["--dt-repo-url"],
    ],
    [
      [`--commit=${validSha}`, "--dt-repo-url=https://git.security.cab/a/../b", `--out-pack=${join(badCwd, "p2.pack")}`, `--out-json=${join(badCwd, "p2.json")}`],
      ["--dt-repo-url"],
    ],
    [
      [`--commit=${validSha}`, "--dt-repo-url=https://git.security.cab/%2e%2e/developing-today/code.git", `--out-pack=${join(badCwd, "p3.pack")}`, `--out-json=${join(badCwd, "p3.json")}`],
      ["--dt-repo-url"],
    ],
    [
      [`--commit=${validSha}`, "--dt-repo-url=https://git.security.cab/developing-today/%2e/code.git", `--out-pack=${join(badCwd, "p4.pack")}`, `--out-json=${join(badCwd, "p4.json")}`],
      ["--dt-repo-url"],
    ],
    [
      [`--commit=${validSha}`, "--dt-repo-url=https://git.security.cab/other/repo.git", `--out-pack=${join(badCwd, "p5.pack")}`, `--out-json=${join(badCwd, "p5.json")}`],
      ["--dt-repo-url"],
    ],
    [
      ["--commit", validSha, "--dt-repo-url", validUrl, "--out-pack", "--bogus-unknown-flag", "--out-json", join(badCwd, "out.json")],
      ["--out-pack", "--bogus-unknown-flag"],
    ],
    [
      ["--commit", validSha, "--dt-repo-url", validUrl, "--out-pack", "-x", "--out-json", join(badCwd, "out.json")],
      ["--out-pack", "-x"],
    ],
    [
      ["--commit", validSha, "--dt-repo-url", validUrl, "--out-pack", "--", "--out-json", join(badCwd, "out.json")],
      ["--out-pack", "--"],
    ],
  ];
  for (const [args, expectedTokens] of defect5Cases) {
    const res = spawnSync(process.execPath, [scriptPath, ...args], { cwd: badCwd, encoding: "utf8" });
    assert.equal(res.status, 2, `Expected exit 2 for ${args.join(" ")}, got ${res.status} (${res.stderr})`);
    for (const tok of expectedTokens) {
      assert.ok(res.stderr.includes(tok), `stderr must name "${tok}", got: ${res.stderr}`);
    }
    assert.deepEqual(readdirSync(badCwd), [], `Zero files must be created for rejected args: ${args.join(" ")}`);
  }

  // Both `--opt value` and `--opt=value` produce byte-identical pack & JSON
  const commitSha = "19fb77cc32ffff53e292d35e0d2389910a15a9d8";
  const dtRepoUrl = "https://git.security.cab/developing-today/code.git";
  const outPack1 = join(dir, "sub1/deploy.pack");
  const outJson1 = join(dir, "sub1/deploy.json");
  const outPack2 = join(dir, "sub2/deploy.pack");
  const outJson2 = join(dir, "sub2/deploy.json");

  const r1 = runCli([
    "--commit", commitSha,
    "--dt-repo-url", dtRepoUrl,
    "--out-pack", outPack1,
    "--out-json", outJson1,
  ]);
  assert.equal(r1.status, 0, r1.stderr);

  const r2 = runCli([
    `--commit=${commitSha}`,
    `--dt-repo-url=${dtRepoUrl}`,
    `--out-pack=${outPack2}`,
    `--out-json=${outJson2}`,
  ]);
  assert.equal(r2.status, 0, r2.stderr);

  const pack1 = readFileSync(outPack1);
  const pack2 = readFileSync(outPack2);
  assert.deepEqual(pack1, pack2, "--opt value and --opt=value must produce identical pack bytes");
  assert.equal(readFileSync(outJson1, "utf8"), readFileSync(outJson2, "utf8"));

  const summary = JSON.parse(readFileSync(outJson1, "utf8"));
  assert.equal(summary.ok, true);
  assert.equal(summary.commitSha, commitSha);
  assert.equal(summary.worker, "id-launchpad");
  assert.equal(summary.dtRepoUrl, dtRepoUrl);
  assert.equal(summary.packBytes, pack1.byteLength);
  assert.equal(summary.packSha256, await sha256Hex(pack1));
  assert.ok(summary.ids.repoId && summary.ids.githubRepoId && summary.ids.dtRepoId && summary.ids.commitId && summary.ids.deployId);
  assert.deepEqual(summary.spdxIds, ["Apache-2.0", "MIT"]);
  assert.equal(summary.licenseFileIds.length, 3);
  const mitEntry = summary.licenseFileIds.find((f) => f.filename === "LICENSE-MIT");
  const noticeEntry = summary.licenseFileIds.find((f) => f.filename === "NOTICE");
  assert.ok(mitEntry && noticeEntry);
  assert.equal(mitEntry.id, noticeEntry.id, "LICENSE-MIT and NOTICE share identical bytes and must deduplicate to the same LicenseFile ID");
});

test("ORA-DEPLOY-PROVENANCE-ROUTES: GET self-ingests bundled deploy.pack into D1+R2; POST fails closed without token and ingests binary & JSON with valid token", async (t) => {
  const { default: worker } = await workerModPromise;
  const { buildDeployProvenance } = await import("../scripts/build-deploy-provenance.mjs");

  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const d1 = makeGraphD1Adapter(sqlite);
  const r2 = makeStatefulR2();

  const commitA = "1111111111111111111111111111111111111111";
  const commitB = "2222222222222222222222222222222222222222";
  const commitC = "3333333333333333333333333333333333333333";
  const dtUrl = "https://git.security.cab/developing-today/code.git";
  const builtA = buildDeployProvenance({ commit: commitA, dtRepoUrl: dtUrl });
  const builtB = buildDeployProvenance({ commit: commitB, dtRepoUrl: dtUrl });

  // 1. 503 when GRAPH / GRAPH_BLOBS unavailable
  const unavailRes = await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy"), {
    VERSION: commitA,
  });
  assert.equal(unavailRes.status, 503);

  // 2. 400 on malformed ?commit or unknown query param
  const baseEnv = {
    VERSION: commitA,
    GRAPH: d1,
    GRAPH_BLOBS: r2,
    STARTER: {
      async fetch(req) {
        if (new URL(req.url).pathname === "/try/provenance/deploy.pack") {
          return new Response(builtA.packBytes, { status: 200, headers: { "content-type": "application/octet-stream" } });
        }
        return new Response("not found", { status: 404 });
      },
    },
  };
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy?commit=bad"), baseEnv)).status,
    400,
  );
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy?extra=1"), baseEnv)).status,
    400,
  );

  // 3. Mismatched bundled pack (commitB != env.VERSION=commitA) must NOT be ingested
  const mismatchEnv = {
    ...baseEnv,
    STARTER: {
      async fetch() {
        return new Response(builtB.packBytes, { status: 200 });
      },
    },
  };
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy"), mismatchEnv)).status,
    404,
  );

  // 4. First GET self-ingests bundled deploy.pack into cold D1 + R2 and returns D1-verified JSON
  const firstGet = await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy"), baseEnv);
  assert.equal(firstGet.status, 200);
  const bodyA = await firstGet.json();
  assert.equal(bodyA.ok, true);
  assert.equal(bodyA.persisted, true);
  assert.equal(bodyA.commitSha, commitA);
  assert.equal(bodyA.ids.deployId, builtA.summary.ids.deployId);
  assert.equal(bodyA.ids.commitId, builtA.summary.ids.commitId);
  assert.equal(bodyA.ids.repoId, builtA.summary.ids.repoId);
  assert.equal(bodyA.ids.githubRepoId, builtA.summary.ids.githubRepoId);
  assert.equal(bodyA.ids.dtRepoId, builtA.summary.ids.dtRepoId);
  assert.equal(bodyA.deployRecord.commitSha, commitA);
  assert.equal(bodyA.gitCommit.sha, commitA);
  assert.equal(bodyA.repo.fullName, "developing-today/code");
  assert.equal(bodyA.githubRepo.url, "https://github.com/developing-today/code");
  assert.equal(bodyA.dtRepo.url, dtUrl);
  assert.deepEqual(bodyA.spdxIds, ["Apache-2.0", "MIT"]);
  assert.equal(bodyA.licenseFiles.length, 3);
  assert.ok(r2.store.size >= 1, "LICENSE-APACHE-2.0 (>4 KiB) must be persisted in R2 GRAPH_BLOBS");

  // 5. Second GET serves straight from D1 even with STARTER returning 404
  const noStarterEnv = { ...baseEnv, STARTER: { async fetch() { return new Response(null, { status: 404 }); } } };
  const cachedGet = await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy"), noStarterEnv);
  assert.equal(cachedGet.status, 200);
  assert.equal((await cachedGet.json()).ids.deployId, builtA.summary.ids.deployId);

  // 6. Unpersisted historical commit returns 404
  assert.equal(
    (await worker.fetch(new Request(`https://id-launchpad.example/try/provenance/deploy?commit=${commitB}`), noStarterEnv)).status,
    404,
  );

  // 7. POST fails closed 503 if DEPLOY_PROVENANCE_TOKEN unset, 401 on wrong token
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy", {
      method: "POST",
      headers: { "content-type": "application/vnd.id.graph-pack+v2" },
      body: builtB.packBytes,
    }), noStarterEnv)).status,
    503,
  );
  const authEnv = { ...noStarterEnv, DEPLOY_PROVENANCE_TOKEN: "deploy-secret-token-xyz" };
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy", {
      method: "POST",
      headers: {
        authorization: "Bearer wrong-token",
        "content-type": "application/vnd.id.graph-pack+v2",
      },
      body: builtB.packBytes,
    }), authEnv)).status,
    401,
  );

  // 8. POST binary id.graph-pack/v2 with valid token persists commitB and verifies via D1
  const postBin = await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy", {
    method: "POST",
    headers: {
      authorization: "Bearer deploy-secret-token-xyz",
      "content-type": "application/vnd.id.graph-pack+v2",
    },
    body: builtB.packBytes,
  }), authEnv);
  assert.equal(postBin.status, 200);
  const postBinBody = await postBin.json();
  assert.equal(postBinBody.ok, true);
  assert.equal(postBinBody.persisted, true);
  assert.equal(postBinBody.commitSha, commitB);
  assert.equal(postBinBody.ids.deployId, builtB.summary.ids.deployId);

  // 9. POST JSON with valid token persists commitC and verifies via GET ?commit=commitC
  const postJson = await worker.fetch(new Request("https://id-launchpad.example/try/provenance/deploy", {
    method: "POST",
    headers: {
      authorization: "Bearer deploy-secret-token-xyz",
      "content-type": "application/json",
    },
    body: JSON.stringify({
      commitSha: commitC,
      worker: "id-launchpad",
      dtRepoUrl: dtUrl,
      spdxExpression: "MIT OR Apache-2.0",
      licenseFiles: [{ filename: "LICENSE-MIT", text: "MIT License\nCopyright (c) 2026\n", spdxIds: ["MIT"] }],
    }),
  }), authEnv);
  assert.equal(postJson.status, 200);
  const postJsonBody = await postJson.json();
  assert.equal(postJsonBody.commitSha, commitC);
  assert.equal(postJsonBody.persisted, true);

  const getC = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/deploy?commit=${commitC}`),
    authEnv,
  );
  assert.equal(getC.status, 200);
  assert.equal((await getC.json()).commitSha, commitC);
});

test("ORA-R2-LARGE-UPLOAD-PROVENANCE-CARTRIDGE-SYNC-AND-COMPILE-WIRING: >1 MiB PUT persists O(1) provenance, hydrates cartridge launch, syncs SuperWorld with history, and PublicLaunchpad wires compileService", async (t) => {
  const { PublicLaunchpad } = await workerModPromise;
  const { catalogDb } = await import("./catalog-db.mjs");
  const { buildRocSourcePlanProofStatement } = await import("../src/source-compile.mjs");

  const storage = catalogDb();
  t.after(storage.close);
  const graphSqlite = new DatabaseSync(":memory:");
  t.after(() => graphSqlite.close());
  const graphD1 = makeGraphD1Adapter(graphSqlite);
  const graphBlobs = makeStatefulR2();
  const packagesBucket = makeStatefulR2();

  const superSyncCalls = [];
  const superNs = {
    idFromName: (name) => ({ name }),
    get: () => ({
      async fetch(req) {
        superSyncCalls.push({
          path: new URL(req.url).pathname,
          body: await req.json(),
        });
        return Response.json({ ok: true });
      },
    }),
  };

  // Generate an Ed25519 keypair to verify PublicLaunchpad wires createLiveCompileService(this.env)
  const keyPair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const pubRaw = new Uint8Array(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const builderPubHex = Array.from(pubRaw, (b) => b.toString(16).padStart(2, "0")).join("");

  const pendingWaitUntils = [];
  const doState = {
    storage,
    waitUntil(p) {
      pendingWaitUntils.push(p);
    },
  };
  const curatorId = "u-" + "c".repeat(64);
  const doEnv = {
    GRAPH: graphD1,
    GRAPH_BLOBS: graphBlobs,
    PACKAGES: packagesBucket,
    STARTER: { async fetch() { return new Response(null, { status: 404 }); } },
    SUPER_WORLD: superNs,
    COMPILE_BUILDER_PUBLIC_KEY: builderPubHex,
  };
  const launchpad = new PublicLaunchpad(doState, doEnv);

  const origin = "https://id-launchpad.example";
  const bigBytes = new Uint8Array(1048576 + 1024);
  bigBytes[0] = 0x2e; // arbitrary >1 MiB GBA ROM bytes
  bigBytes[bigBytes.length - 1] = 0x7f;
  const bigSha = await sha256Hex(bigBytes);
  const commitSha = "a".repeat(40);

  const baseCartListing = {
    kind: "cartridge",
    namespace: curatorId,
    name: "Mega GBA Quest",
    description: "Large >1 MiB GBA homebrew cartridge for R2 provenance test.",
    version: "1.0.0",
    topology: "local",
    primaryGenre: "adventure",
    platforms: ["Web"],
    systemId: "gba",
    spdx: "MIT",
    licenseState: "declared",
    cartridgeSha256: bigSha,
    upstreamUrl: `https://github.com/developing-today/code/tree/${commitSha}/roms`,
    upstreamRevision: commitSha,
  };

  // 1. Invalid provenance (copyleft GPL-3.0-only) MUST fail closed 400 on prepare BEFORE reserving R2 slot
  const badPrepRes = await launchpad.fetch(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: {
        origin,
        "content-type": "application/json",
        "x-explorer-curator": curatorId,
      },
      body: JSON.stringify({
        op: "prepare",
        listing: baseCartListing,
        filename: "mega-gba-quest.gba",
        size: bigBytes.byteLength,
        sha256: bigSha,
        spdx: "GPL-3.0-only",
      }),
    }),
  );
  assert.equal(badPrepRes.status, 400);
  const pendingRowsAfterFail = storage.sql.exec("SELECT count(*) AS n FROM package_objects").toArray()[0].n;
  assert.equal(pendingRowsAfterFail, 0, "Failed provenance validation on prepare must NOT reserve a package_objects slot");

  // 2. Valid >1 MiB prepare with provenance (licenseFiles, repo, dtRepo, commit) succeeds
  const prepRes = await launchpad.fetch(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: {
        origin,
        "content-type": "application/json",
        "x-explorer-curator": curatorId,
      },
      body: JSON.stringify({
        op: "prepare",
        listing: baseCartListing,
        filename: "mega-gba-quest.gba",
        size: bigBytes.byteLength,
        sha256: bigSha,
        spdx: "MIT",
        licenseFiles: [{ filename: "LICENSE", text: "MIT License\nCopyright 2026 Mega GBA\n", spdxIds: ["MIT"] }],
        repo: { fullName: "developing-today/code" },
        dtRepo: "https://git.security.cab/developing-today/code.git",
        commit: commitSha,
      }),
    }),
  );
  assert.equal(prepRes.status, 200);
  const { upload } = await prepRes.json();
  assert.ok(upload && upload.length === 36);

  // 3. Stream PUT /try/store/api?upload=<uuid>
  const putRes = await launchpad.fetch(
    new Request(`${origin}/try/store/api?upload=${upload}`, {
      method: "PUT",
      headers: {
        origin,
        "content-type": "application/octet-stream",
        "content-length": String(bigBytes.byteLength),
        "x-explorer-curator": curatorId,
      },
      body: bigBytes,
    }),
  );
  assert.equal(putRes.status, 200);
  await Promise.all(pendingWaitUntils.splice(0));

  const putBody = await putRes.json();
  assert.ok(putBody.id, "PUT must return listing ID");
  assert.ok(putBody.placement, "PUT must create a Warehouse cabinet placement");
  assert.equal(
    putBody.launch,
    `/try/system/gba/?cart=mega-gba-quest&appId=${encodeURIComponent(putBody.id)}`,
    `Expected hydrated cartridge launch URL, got: ${putBody.launch}`,
  );
  assert.ok(putBody.provenance, "PUT must return provenance metadata");
  assert.equal(putBody.provenance.graphPersisted, true);
  assert.ok(putBody.provenance.graphIds.artifactId);
  assert.ok(putBody.provenance.graphIds.repoId);
  assert.ok(putBody.provenance.graphIds.githubRepoId);
  assert.ok(putBody.provenance.graphIds.dtRepoId);
  assert.ok(putBody.provenance.graphIds.commitId);
  assert.equal(putBody.provenance.graphIds.licenseFileIds.length, 1);

  // Verify O(1) id.r2-package-artifact/v1 node persisted in D1
  const r2ArtifactRow = graphSqlite
    .prepare("SELECT id, body FROM objects WHERE id = ?")
    .get(putBody.provenance.graphIds.artifactId);
  assert.ok(r2ArtifactRow, "id.r2-package-artifact/v1 node must be persisted in D1");
  assert.equal(JSON.parse(r2ArtifactRow.body).label, "id.r2-package-artifact/v1");

  // Verify PUT triggered SuperWorld /internal/cabinets/sync with both placements AND history
  assert.equal(superSyncCalls.length, 1, "PUT upload must trigger SuperWorld /internal/cabinets/sync");
  assert.equal(superSyncCalls[0].path, "/internal/cabinets/sync");
  assert.ok(superSyncCalls[0].body.placements.some((p) => p.id === putBody.id));
  assert.ok(Array.isArray(superSyncCalls[0].body.history) && superSyncCalls[0].body.history.length >= 1);
  assert.ok(
    superSyncCalls[0].body.history.some((h) => h.id === putBody.id && h.reason === "auto"),
    "PUT sync must include the new cabinet auto-placement history row",
  );

  // 4. Verify PublicLaunchpad wires createLiveCompileService(this.env) into storeResponse
  const rocFiles = [
    {
      path: "apps/demo/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 1\n',
    },
  ];
  const planRes = await launchpad.fetch(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json", "x-explorer-curator": curatorId },
      body: JSON.stringify({
        op: "compile_source",
        targetKind: "roc",
        profile: "roc-web-wasm",
        files: rocFiles,
        entry: "apps/demo/web/main.roc",
        spdx: "MIT",
      }),
    }),
  );
  assert.equal(planRes.status, 200);
  const planBody = await planRes.json();
  assert.equal(planBody.status, "isolated-build-required");
  assert.ok(planBody.buildPlan);

  const wasmBytes = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const at = Date.now();
  const statement = buildRocSourcePlanProofStatement(planBody.buildPlan, wasmBytes, at);
  const sigRaw = new Uint8Array(await crypto.subtle.sign("Ed25519", keyPair.privateKey, new TextEncoder().encode(statement)));
  const sigHex = Array.from(sigRaw, (b) => b.toString(16).padStart(2, "0")).join("");

  const admittedRes = await launchpad.fetch(
    new Request(`${origin}/try/store/api`, {
      method: "POST",
      headers: { origin, "content-type": "application/json", "x-explorer-curator": curatorId },
      body: JSON.stringify({
        op: "compile_source",
        targetKind: "roc",
        profile: "roc-web-wasm",
        files: rocFiles,
        entry: "apps/demo/web/main.roc",
        spdx: "MIT",
        buildProof: {
          builder: builderPubHex,
          at,
          record: statement,
          signature: sigHex,
          base64: Buffer.from(wasmBytes).toString("base64"),
        },
      }),
    }),
  );
  assert.equal(admittedRes.status, 200);
  const admittedBody = await admittedRes.json();
  assert.equal(admittedBody.ok, true);
  assert.equal(admittedBody.status, "compiled");
  assert.equal(admittedBody.compilerMode, "isolated-proof");
});
