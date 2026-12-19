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

function stripJsonc(text) {
  return text.replace(/\/\*[\s\S]*?\*\/|^\s*\/\/.*$|(?<=[^:])\/\/.*$/gm, "");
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
  return {
    async get(key) {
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

  for (const rawBadUrl of [
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/../other?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/%2e%2e/other?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a%2fb?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a\\b?exp=9999999999&sig=" + "a".repeat(64),
    "https://assets.example.com/try/r2/signed/package/launchpad/v1/a%00b?exp=9999999999&sig=" + "a".repeat(64),
  ]) {
    const res = await verifySignedR2Request(new Request(rawBadUrl), secret, now);
    assert.equal(res.ok, false);
    assert.equal(res.status, 400);
  }

  // End-to-end Worker fetch: unconfigured returns 503; valid signed URL serves private, no-store
  const envUnconfigured = {
    GRAPH_BLOBS: makeFakeR2({ [privBlobKey]: "secret-bytes" }),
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

  const okRes = await worker.fetch(new Request(liveMinted.url), {
    ...envUnconfigured,
    R2_SIGNED_URL_SECRET: secret,
  });
  assert.equal(okRes.status, 200);
  assert.equal(okRes.headers.get("cache-control"), "private, no-store");
  assert.equal(okRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(okRes.headers.get("content-security-policy"), "default-src 'none'; sandbox");
  assert.equal(okRes.headers.get("referrer-policy"), "no-referrer");
  assert.equal(await okRes.text(), "secret-bytes");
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

  // Immutable digest-pinned public run: 200 with 1y immutable Cache-Control + ETag
  const pubRunUrl = `https://id-launchpad.example/try/r2/public/run/${runId}?digest=${expectedDigest}`;
  const runRes = await worker.fetch(new Request(pubRunUrl), env);
  assert.equal(runRes.status, 200);
  assert.equal(runRes.headers.get("cache-control"), "public, max-age=31536000, immutable");
  assert.equal(runRes.headers.get("etag"), `"sha256-${expectedDigest}"`);
  assert.equal(runRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(runRes.headers.get("access-control-allow-origin"), "*");
  assert.equal(await runRes.text(), expectedJson);

  // HEAD request returns matching headers with empty body
  const headRes = await worker.fetch(new Request(pubRunUrl, { method: "HEAD" }), env);
  assert.equal(headRes.status, 200);
  assert.equal(headRes.headers.get("etag"), `"sha256-${expectedDigest}"`);
  assert.equal((await headRes.arrayBuffer()).byteLength, 0);

  // Conditional GET returns 304 Not Modified
  const notMod = await worker.fetch(
    new Request(pubRunUrl, { headers: { "if-none-match": `"sha256-${expectedDigest}"` } }),
    env,
  );
  assert.equal(notMod.status, 304);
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

test("ORA-CONFIG-JSONC: wrangler.launchpad.jsonc stays valid JSONC with active bindings intact and no unprovisioned queues/kv/routes", () => {
  const raw = readFileSync(new URL("../wrangler.launchpad.jsonc", import.meta.url), "utf8");
  const cfg = JSON.parse(stripJsonc(raw));

  assert.equal(cfg.name, "id-launchpad");
  assert.equal(cfg.main, "src/realms-release.ts");
  assert.equal("queues" in cfg, false);
  assert.equal("kv_namespaces" in cfg, false);
  assert.equal("routes" in cfg, false);

  assert.deepEqual(cfg.d1_databases.map((d) => d.binding), ["GRAPH"]);
  assert.deepEqual(cfg.r2_buckets.map((b) => b.binding), ["GRAPH_BLOBS", "PACKAGES"]);
  assert.deepEqual(
    cfg.durable_objects.bindings.map((b) => b.name),
    ["STORE", "SUPER_WORLD"],
  );
});
