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
    ["STORE", "SUPER_WORLD", "LEDGER"],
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
