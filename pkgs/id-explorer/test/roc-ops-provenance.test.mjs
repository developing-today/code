// Unit tests for /try/provenance/roc-ops (POST auth, payload validation, D1+R2 persistence,
// GET/HEAD readback, and env.STARTER self-ingest fallback).
// Executes the genuine bundled pkgs/id-explorer/src/public.ts module.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { build } from "esbuild";

let tempBundleDir = null;
const workerModPromise = (async () => {
  const { outputFiles } = await build({
    entryPoints: [new URL("../src/public.ts", import.meta.url).pathname],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  tempBundleDir = mkdtempSync(join(tmpdir(), "roc-ops-prov-worker-"));
  const file = join(tempBundleDir, "public.mjs");
  writeFileSync(file, outputFiles[0].text, "utf8");
  return import("file://" + file);
})();

test.after(() => {
  if (tempBundleDir) rmSync(tempBundleDir, { recursive: true, force: true });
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
  return {
    store,
    async head(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return { key: k, size: entry.size, checksums: entry.checksums };
    },
    async put(k, data, opts = {}) {
      let bytes;
      if (data instanceof Uint8Array) bytes = new Uint8Array(data);
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else bytes = new Uint8Array(await new Response(data).arrayBuffer());
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) return null;
      const shaBuf = createHash("sha256").update(bytes).digest();
      const entry = { bodyBytes: bytes, size: bytes.byteLength, checksums: { sha256: shaBuf.buffer } };
      store.set(k, entry);
      return { key: k, size: entry.size, checksums: entry.checksums, etag: shaBuf.toString("hex") };
    },
    async get(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return {
        size: entry.size,
        checksums: entry.checksums,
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

const SAMPLE_ROC_OPS = {
  schema: "id.roc.graph-ops/v1",
  operations: [
    { op: "node", namespace: "roc-app", name: "alpha" },
    { op: "ref", hash: "a".repeat(64), size: 42, label: "alpha/app.toml", format: "text" },
    { op: "link", from: "$1", relation: "manifest-for", to: "$0" },
    { op: "node", namespace: "roc-app", name: "beta" },
    { op: "ref", hash: "b".repeat(64), size: 17, label: "beta/app.toml", format: "text" },
    { op: "link", from: "$4", relation: "manifest-for", to: "$3" },
  ],
};

test("POST /try/provenance/roc-ops enforces fail-closed auth, validates payload, and persists to D1+R2 (oracle: /try/provenance/deploy auth & D1 readback contract)", async (t) => {
  const { default: worker } = await workerModPromise;
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const d1 = makeGraphD1Adapter(sqlite);
  const r2 = makeStatefulR2();

  const commitA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const commitB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const baseEnv = { VERSION: commitA, GRAPH: d1, GRAPH_BLOBS: r2 };

  // 1. 503 when DEPLOY_PROVENANCE_TOKEN is unconfigured
  const unconfigured = await worker.fetch(
    new Request("https://id-launchpad.example/try/provenance/roc-ops", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(SAMPLE_ROC_OPS),
    }),
    baseEnv,
  );
  assert.equal(unconfigured.status, 503);

  const authEnv = { ...baseEnv, DEPLOY_PROVENANCE_TOKEN: "roc-prov-secret-token" };

  // 2. 401 when bearer token is missing or wrong
  for (const authHeader of [undefined, "Bearer wrong-token", "Basic abc"]) {
    const headers = { "content-type": "application/json" };
    if (authHeader) headers.authorization = authHeader;
    const res = await worker.fetch(
      new Request("https://id-launchpad.example/try/provenance/roc-ops", {
        method: "POST",
        headers,
        body: JSON.stringify(SAMPLE_ROC_OPS),
      }),
      authEnv,
    );
    assert.equal(res.status, 401, `expected 401 for auth=${authHeader}`);
  }

  // 3. 400 on malformed JSON, wrong schema, or empty operations
  for (const badBody of [
    "",
    "{not-json",
    JSON.stringify({ schema: "wrong/v1", operations: [{ op: "node" }] }),
    JSON.stringify({ schema: "id.roc.graph-ops/v1", operations: [] }),
    JSON.stringify({ schema: "id.roc.graph-ops/v1" }),
  ]) {
    const res = await worker.fetch(
      new Request("https://id-launchpad.example/try/provenance/roc-ops", {
        method: "POST",
        headers: {
          authorization: "Bearer roc-prov-secret-token",
          "content-type": "application/json",
        },
        body: badBody,
      }),
      authEnv,
    );
    assert.equal(res.status, 400, `expected 400 for body=${badBody}`);
  }

  // 4. 200 on valid authenticated POST; verifies R2 blob + D1 readback
  const postRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`, {
      method: "POST",
      headers: {
        authorization: "Bearer roc-prov-secret-token",
        "content-type": "application/json",
      },
      body: JSON.stringify(SAMPLE_ROC_OPS),
    }),
    authEnv,
  );
  assert.equal(postRes.status, 200);
  const posted = await postRes.json();
  assert.equal(posted.ok, true);
  assert.equal(posted.ingested, true);
  assert.equal(posted.commit, commitB);
  assert.equal(posted.schema, "id.roc.graph-ops/v1");
  assert.equal(posted.operationCount, SAMPLE_ROC_OPS.operations.length);
  assert.equal(posted.appCount, 2);
  assert.match(posted.blobHash, /^[0-9a-f]{64}$/);
  assert.ok(r2.store.has(`roc-provenance/${posted.blobHash}.json`), "ops JSON blob must be stored in GRAPH_BLOBS R2");

  // 5. Subsequent GET & HEAD read back from D1
  const getRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`),
    authEnv,
  );
  assert.equal(getRes.status, 200);
  const fetched = await getRes.json();
  assert.equal(fetched.source, "d1");
  assert.equal(fetched.commit, commitB);
  assert.equal(fetched.operationCount, SAMPLE_ROC_OPS.operations.length);
  assert.equal(fetched.appCount, 2);
  assert.equal(fetched.blobHash, posted.blobHash);

  const headRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`, { method: "HEAD" }),
    authEnv,
  );
  assert.equal(headRes.status, 200);
});

test("GET /try/provenance/roc-ops self-ingests from env.STARTER for env.VERSION and caches in D1 (oracle: /try/provenance/deploy self-ingest fallback)", async (t) => {
  const { default: worker } = await workerModPromise;
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const d1 = makeGraphD1Adapter(sqlite);
  const r2 = makeStatefulR2();

  const commitA = "1111111111111111111111111111111111111111";
  const commitOther = "2222222222222222222222222222222222222222";
  const starterEnv = {
    VERSION: commitA,
    GRAPH: d1,
    GRAPH_BLOBS: r2,
    STARTER: {
      async fetch(req) {
        if (new URL(req.url).pathname === "/roc-provenance-graph-ops.json") {
          return new Response(JSON.stringify(SAMPLE_ROC_OPS), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        return new Response("not found", { status: 404 });
      },
    },
  };

  // Query param validation: 400 on bad commit or unknown param
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/roc-ops?commit=not-a-sha"), starterEnv)).status,
    400,
  );
  assert.equal(
    (await worker.fetch(new Request("https://id-launchpad.example/try/provenance/roc-ops?extra=1"), starterEnv)).status,
    400,
  );

  // Unpersisted non-VERSION commit must return 404 (never self-ingest env.VERSION's asset under another commit)
  assert.equal(
    (await worker.fetch(new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitOther}`), starterEnv)).status,
    404,
  );

  // First GET for env.VERSION self-ingests from env.STARTER /roc-provenance-graph-ops.json into D1 + R2
  const firstGet = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitA}`),
    starterEnv,
  );
  assert.equal(firstGet.status, 200);
  const body = await firstGet.json();
  assert.equal(body.ok, true);
  assert.equal(body.source, "d1");
  assert.equal(body.commit, commitA);
  assert.equal(body.schema, "id.roc.graph-ops/v1");
  assert.equal(body.operationCount, SAMPLE_ROC_OPS.operations.length);
  assert.equal(body.appCount, 2);
  assert.match(body.blobHash, /^[0-9a-f]{64}$/);
  assert.ok(r2.store.has(`roc-provenance/${body.blobHash}.json`));

  // Second GET serves straight from D1 even when STARTER returns 404
  const noStarterEnv = {
    ...starterEnv,
    STARTER: { async fetch() { return new Response(null, { status: 404 }); } },
  };
  const cachedGet = await worker.fetch(
    new Request("https://id-launchpad.example/try/provenance/roc-ops"),
    noStarterEnv,
  );
  assert.equal(cachedGet.status, 200);
  const cachedBody = await cachedGet.json();
  assert.equal(cachedBody.commit, commitA);
  assert.equal(cachedBody.source, "d1");
  assert.equal(cachedBody.blobHash, body.blobHash);
});

test("POST /try/provenance/roc-ops rejects malformed operations elements, mismatched commits, and unknown/duplicate query params without persisting (oracle: id.roc.graph-ops/v1 op-element schema & strict query/commit consistency)", async (t) => {
  const { default: worker } = await workerModPromise;
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const d1 = makeGraphD1Adapter(sqlite);
  const r2 = makeStatefulR2();

  const commitA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const commitB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const authEnv = {
    VERSION: commitA,
    GRAPH: d1,
    GRAPH_BLOBS: r2,
    DEPLOY_PROVENANCE_TOKEN: "roc-prov-secret-token",
  };
  const authHeaders = {
    authorization: "Bearer roc-prov-secret-token",
    "content-type": "application/json",
  };

  // 1. Malformed operations elements -> HTTP 400 (invalid_operations) and nothing persisted
  for (const badOps of [
    [null, 123, "bad"],
    [{}],
    [{ op: "" }],
    [{ op: "bogus" }],
    [[]],
    [{ op: "node", namespace: "roc-app", name: "alpha" }, { op: "unknown" }],
  ]) {
    const res = await worker.fetch(
      new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`, {
        method: "POST",
        headers: authHeaders,
        body: JSON.stringify({ schema: "id.roc.graph-ops/v1", operations: badOps }),
      }),
      authEnv,
    );
    assert.equal(res.status, 400, `expected 400 for operations=${JSON.stringify(badOps)}`);
    const errBody = await res.json();
    assert.equal(errBody.ok, false);
    assert.equal(errBody.error, "invalid_operations");
  }
  assert.equal(r2.store.size, 0, "malformed operations must not write to R2");
  const getAfterBadOps = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`),
    authEnv,
  );
  assert.equal(getAfterBadOps.status, 404, "malformed operations must not persist to D1");

  // 2. Mismatched ?commit= vs body.commit -> HTTP 400 (commit_mismatch) and nothing persisted
  const mismatchRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify({ ...SAMPLE_ROC_OPS, commit: commitA }),
    }),
    authEnv,
  );
  assert.equal(mismatchRes.status, 400);
  const mismatchBody = await mismatchRes.json();
  assert.equal(mismatchBody.ok, false);
  assert.equal(mismatchBody.error, "commit_mismatch");
  assert.equal(r2.store.size, 0, "mismatched commit must not write to R2");

  // 3. Unknown or duplicate query parameters on POST -> HTTP 400 (invalid_query) and nothing persisted
  for (const badUrl of [
    "https://id-launchpad.example/try/provenance/roc-ops?extra=1",
    `https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}&extra=1`,
    `https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}&commit=${commitB}`,
  ]) {
    const res = await worker.fetch(
      new Request(badUrl, {
        method: "POST",
        headers: authHeaders,
        body: JSON.stringify(SAMPLE_ROC_OPS),
      }),
      authEnv,
    );
    assert.equal(res.status, 400, `expected 400 for url=${badUrl}`);
    const errBody = await res.json();
    assert.equal(errBody.ok, false);
    assert.equal(errBody.error, "invalid_query");
  }
  assert.equal(r2.store.size, 0, "invalid POST query params must not write to R2");
  const getAfterBadQuery = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`),
    authEnv,
  );
  assert.equal(getAfterBadQuery.status, 404, "invalid POST query params must not persist to D1");

  // 4. Matching ?commit= and body.commit with all valid op kinds succeeds -> HTTP 200
  const allValidOps = {
    schema: "id.roc.graph-ops/v1",
    commit: commitB,
    operations: [
      { op: "node", namespace: "roc-app", name: "alpha" },
      { op: "ref", hash: "a".repeat(64), size: 10, label: "alpha/app.toml" },
      { op: "link", from: "$1", relation: "manifest-for", to: "$0" },
      { op: "property", target: "$0", key: "kind", value: "game" },
      { op: "file", path: "alpha/main.roc", hash: "b".repeat(64) },
    ],
  };
  const okRes = await worker.fetch(
    new Request(`https://id-launchpad.example/try/provenance/roc-ops?commit=${commitB}`, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify(allValidOps),
    }),
    authEnv,
  );
  assert.equal(okRes.status, 200);
  const okBody = await okRes.json();
  assert.equal(okBody.ok, true);
  assert.equal(okBody.commit, commitB);
  assert.equal(okBody.operationCount, 5);
  assert.equal(okBody.appCount, 1);
});

test("GET and HEAD /packaged-provenance.json serve bundled asset from env.STARTER and fail closed with 404 when absent (oracle: Launchpad packaged-provenance static asset contract under run_worker_first)", async () => {
  const { default: worker } = await workerModPromise;
  const sampleCatalog = {
    schema: "id.roc.packaged-provenance/v1",
    apps: [{ name: "alpha", sha256: "a".repeat(64) }],
  };
  const starterEnv = {
    VERSION: "1111111111111111111111111111111111111111",
    STARTER: {
      async fetch(req) {
        if (new URL(req.url).pathname === "/packaged-provenance.json") {
          return new Response(JSON.stringify(sampleCatalog), {
            status: 200,
            headers: { "content-type": "application/json", etag: '"prov-etag-1"' },
          });
        }
        return new Response("not found", { status: 404 });
      },
    },
  };

  // 1. GET returns 200 + JSON body + expected security/cache headers
  const getRes = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "GET" }),
    starterEnv,
  );
  assert.equal(getRes.status, 200);
  assert.equal(getRes.headers.get("content-type"), "application/json; charset=utf-8");
  assert.equal(getRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(getRes.headers.get("access-control-allow-origin"), "*");
  assert.equal(getRes.headers.get("etag"), '"prov-etag-1"');
  assert.deepEqual(await getRes.json(), sampleCatalog);

  // 2. HEAD returns 200 with empty body and JSON content-type
  const headRes = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "HEAD" }),
    starterEnv,
  );
  assert.equal(headRes.status, 200);
  assert.equal(headRes.headers.get("content-type"), "application/json; charset=utf-8");
  assert.equal(headRes.headers.get("x-content-type-options"), "nosniff");
  assert.equal(await headRes.text(), "");

  // 3. Disallowed methods return 405 with Allow: GET, HEAD
  const postRes = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "POST" }),
    starterEnv,
  );
  assert.equal(postRes.status, 405);
  assert.equal(postRes.headers.get("allow"), "GET, HEAD");

  // 4. Missing asset in STARTER returns 404 fail-closed (both GET and HEAD)
  const missingAssetEnv = {
    VERSION: "1111111111111111111111111111111111111111",
    STARTER: { async fetch() { return new Response("not found", { status: 404 }); } },
  };
  const missingGet = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "GET" }),
    missingAssetEnv,
  );
  assert.equal(missingGet.status, 404);
  assert.equal((await missingGet.json()).error, "not_found");

  const missingHead = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "HEAD" }),
    missingAssetEnv,
  );
  assert.equal(missingHead.status, 404);
  assert.equal(await missingHead.text(), "");

  // 5. Missing STARTER binding returns 404 fail-closed
  const noStarterRes = await worker.fetch(
    new Request("https://id-launchpad.example/packaged-provenance.json", { method: "GET" }),
    { VERSION: "1111111111111111111111111111111111111111" },
  );
  assert.equal(noStarterRes.status, 404);
});
