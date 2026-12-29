// Hermetic tests for F14: IC-1 freshness-tagged JSON query API (/api/v1/*).
//
// Oracle: exact IC-1 contract in PROJECT.md § IC-1 (schemas, staleness rule,
// deterministic sorted pagination, unavailable pull fallback, fail-closed
// 400/404/503 error responses, headers, and zero R2 key injection).

import assert from "node:assert/strict";
import test from "node:test";

import { computeFreshness, handleApiV1, hasUnsafePathChars } from "../src/api.js";
import worker, { PUBLISHED_REPOS } from "../src/index.js";

const REPO = "developing-today/code";
const FIXED_NOW_ISO = "2026-12-26T04:00:00.000Z";
const FIXED_NOW_MS = Date.parse(FIXED_NOW_ISO);

const OID_MAIN = "1".repeat(40);
const OID_FEAT = "2".repeat(40);
const OID_TAG = "3".repeat(40);
const OID_PR1 = "4".repeat(40);
const OID_PR_FORK = "5".repeat(40);
const OID_DEL = "6".repeat(40);

function makeSeededRng(seed) {
  let state = seed >>> 0;
  return () => {
    state = (state * 1664525 + 1013904223) >>> 0;
    return state / 0x100000000;
  };
}

function makeR2(entries) {
  const calls = [];
  return {
    calls,
    async get(key) {
      calls.push(key);
      if (!(key in entries)) return null;
      const val = entries[key];
      if (typeof val === "string") {
        return {
          async json() {
            return JSON.parse(val);
          },
        };
      }
      return {
        async json() {
          return structuredClone(val);
        },
      };
    },
  };
}

function sampleRefsDoc(overrides = {}) {
  return {
    version: 1,
    repo: REPO,
    generation_id: "gen-20261226-01",
    head_ref: "refs/heads/main",
    head: OID_MAIN,
    pack: "packs/abc.pack",
    pack_bytes: 123456,
    pack_sha256: "a".repeat(64),
    generated_at: "2026-12-26T03:58:00.000Z", // 120s before FIXED_NOW_ISO
    source_provenance: "github-hosted-sync",
    incremental: true,
    refs: [
      { name: "refs/heads/main", oid: OID_MAIN, peeled: null },
      { name: "refs/heads/feat-a", oid: OID_FEAT, peeled: null },
      { name: "refs/tags/v1.0", oid: OID_TAG, peeled: OID_MAIN },
      { name: "refs/pull/42/head", oid: OID_PR1, peeled: null },
      { name: "refs/pull/43/head", oid: OID_PR_FORK, peeled: null, fork: true },
      { name: "refs/heads/removed", oid: OID_DEL, peeled: null },
    ],
    tombstones: [
      { ref: "refs/heads/removed", deleted_at: "2026-12-26T03:00:00Z", last_oid: OID_DEL },
    ],
    ...overrides,
  };
}

function samplePullsDoc(overrides = {}) {
  return {
    repo: REPO,
    generated_at: "2026-12-26T03:55:00.000Z",
    source_provenance: "github-hosted-sync",
    pulls: [
      {
        number: 101,
        title: "Open PR A",
        state: "open",
        draft: false,
        merged: false,
        merged_at: null,
        head_ref: "feat/a",
        head_sha: OID_FEAT,
        head_repo: REPO,
        is_fork: false,
        base_ref: "main",
        labels: ["priority/high", 123],
        author: "alice",
        html_url: "https://github.com/developing-today/code/pull/101",
        gh_updated_at: "2026-12-26T03:50:00Z",
      },
      {
        number: 102,
        title: "Closed PR B",
        state: "closed",
        draft: false,
        merged: true,
        merged_at: "2026-12-26T02:00:00Z",
        head_ref: "feat/b",
        head_sha: OID_MAIN,
        head_repo: "someone/code",
        is_fork: true,
        base_ref: "main",
        labels: ["status:done"],
        author: "bob",
        html_url: "https://github.com/developing-today/code/pull/102",
        gh_updated_at: "2026-12-26T02:00:00Z",
      },
      {
        number: 103,
        title: "Open Draft PR C",
        state: "open",
        draft: true,
        merged: false,
        merged_at: null,
        head_ref: "feat/c",
        head_sha: OID_PR1,
        head_repo: REPO,
        is_fork: false,
        base_ref: "main",
        labels: [],
        author: "carol",
        html_url: "https://github.com/developing-today/code/pull/103",
        gh_updated_at: "2026-12-26T03:54:00Z",
      },
    ],
    ...overrides,
  };
}

async function callApi(path, r2, envExtra = {}, nowMs = FIXED_NOW_MS) {
  const url = new URL(`https://git.security.cab${path}`);
  const request = new Request(url.toString());
  const parts = url.pathname.split("/").filter(Boolean);
  return handleApiV1(
    request,
    url,
    parts,
    { REHOST: r2, ...envExtra },
    {
      publishedRepos: PUBLISHED_REPOS,
      now: () => nowMs,
      loadDoc: async (env, owner, repo) => {
        const obj = await env.REHOST.get(`${owner}/${repo}/refs.json`);
        if (!obj) return null;
        try {
          const doc = await obj.json();
          if (!doc || typeof doc !== "object" || Array.isArray(doc) || !Array.isArray(doc.refs)) {
            return null;
          }
          return doc;
        } catch {
          return null;
        }
      },
    },
  );
}

test("GET /api/v1/repos returns all published repos and marks missing manifests stale", async () => {
  // Oracle: IC-1 GET /api/v1/repos schema.
  const r2 = makeR2({
    [`${REPO}/refs.json`]: sampleRefsDoc(),
  });
  const res = await callApi("/api/v1/repos", r2);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/json; charset=utf-8");
  assert.equal(res.headers.get("cache-control"), "public, max-age=15");
  const body = await res.json();
  assert.equal(body.ok, true);
  assert.equal(body.service, "fleet-git-rehost");
  assert.equal(body.repos.length, PUBLISHED_REPOS.length);

  const codeEntry = body.repos.find((r) => r.repo === REPO);
  assert.deepEqual(codeEntry, {
    repo: REPO,
    head: OID_MAIN,
    head_ref: "refs/heads/main",
    generated_at: "2026-12-26T03:58:00.000Z",
    stale: false,
    read_only: true,
  });

  const fleetEntry = body.repos.find((r) => r.repo === "developing-today/fleet");
  assert.deepEqual(fleetEntry, {
    repo: "developing-today/fleet",
    head: null,
    head_ref: null,
    generated_at: null,
    stale: true,
    read_only: true,
  });
});

test("GET /api/v1/<owner>/<repo>/status returns exact IC-1 schema and filters hidden/tombstoned refs", async () => {
  // Oracle: IC-1 status object fields & counts.
  const r2 = makeR2({
    [`${REPO}/refs.json`]: sampleRefsDoc(),
  });
  const res = await callApi(`/api/v1/${REPO}/status`, r2);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("cache-control"), "public, max-age=15");
  assert.deepEqual(await res.json(), {
    ok: true,
    repo: REPO,
    read_only: true,
    offline_mode: false,
    generation_id: "gen-20261226-01",
    head_ref: "refs/heads/main",
    head: OID_MAIN,
    generated_at: "2026-12-26T03:58:00.000Z",
    age_seconds: 120,
    stale_after_seconds: 3600,
    stale: false,
    refs_count: 4, // main, feat-a, v1.0, pull/42 (excludes fork pull/43 and tombstoned removed)
    heads_count: 2,
    tags_count: 1,
    pull_refs_count: 1,
    tombstones_count: 1,
    source_provenance: "github-hosted-sync",
    pack_bytes: 123456,
    incremental: true,
  });

  // OFFLINE_MODE env flag surfaces offline_mode: true.
  const offRes = await callApi(`/api/v1/${REPO}/status`, r2, { OFFLINE_MODE: "true" });
  assert.equal((await offRes.json()).offline_mode, true);
});

test("status returns 404 for unknown repo and 503 stale:true for missing or corrupt manifest", async () => {
  // Oracle: IC-1 error contract for repo_not_found and manifest_unavailable.
  const r2 = makeR2({
    [`${REPO}/refs.json`]: "{not valid json",
    "developing-today/fleet/refs.json": { head: OID_MAIN, refs: "not-an-array" },
  });

  const unknown = await worker.fetch(
    new Request("https://git.security.cab/api/v1/other-org/other-repo/status"),
    { REHOST: r2 },
  );
  assert.equal(unknown.status, 404);
  assert.equal(unknown.headers.get("content-type"), "application/json; charset=utf-8");
  assert.equal(unknown.headers.get("cache-control"), "no-store");
  assert.deepEqual(await unknown.json(), { ok: false, error: "repo_not_found" });

  const corrupt = await worker.fetch(new Request(`https://git.security.cab/api/v1/${REPO}/status`), {
    REHOST: r2,
  });
  assert.equal(corrupt.status, 503);
  assert.deepEqual(await corrupt.json(), {
    ok: false,
    error: "manifest_unavailable",
    stale: true,
    read_only: true,
  });

  const badShape = await worker.fetch(
    new Request("https://git.security.cab/api/v1/developing-today/fleet/status"),
    { REHOST: r2 },
  );
  assert.equal(badShape.status, 503);
  assert.deepEqual(await badShape.json(), {
    ok: false,
    error: "manifest_unavailable",
    stale: true,
    read_only: true,
  });

  const missing = await worker.fetch(
    new Request("https://git.security.cab/api/v1/developing-today-forks/opencode/status"),
    { REHOST: r2 },
  );
  assert.equal(missing.status, 503);
  assert.deepEqual(await missing.json(), {
    ok: false,
    error: "manifest_unavailable",
    stale: true,
    read_only: true,
  });
});

test("GET /api/v1/<owner>/<repo>/refs paginates deterministically and handles prefix + include_tombstones", async () => {
  // Oracle: IC-1 sorted keyset pagination & tombstone toggle.
  const r2 = makeR2({
    [`${REPO}/refs.json`]: sampleRefsDoc(),
  });

  // Walk all eligible refs with limit=2.
  const collected = [];
  let cursor = null;
  do {
    const qs = cursor ? `?limit=2&cursor=${encodeURIComponent(cursor)}` : "?limit=2";
    const res = await callApi(`/api/v1/${REPO}/refs${qs}`, r2);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.generation_id, "gen-20261226-01");
    assert.equal(body.stale, false);
    collected.push(...body.refs);
    cursor = body.next_cursor;
  } while (cursor !== null);

  assert.deepEqual(collected, [
    { name: "refs/heads/feat-a", oid: OID_FEAT, kind: "head" },
    { name: "refs/heads/main", oid: OID_MAIN, kind: "head" },
    { name: "refs/pull/42/head", oid: OID_PR1, kind: "pull" },
    { name: "refs/tags/v1.0", oid: OID_TAG, kind: "tag" },
  ]);

  // Prefix filter + include_tombstones=1 reveals deleted ref while still hiding fork PR ref.
  const withTombRes = await callApi(
    `/api/v1/${REPO}/refs?prefix=refs/heads/&include_tombstones=1`,
    r2,
  );
  assert.equal(withTombRes.status, 200);
  const withTomb = await withTombRes.json();
  assert.deepEqual(
    withTomb.refs.map((r) => [r.name, Boolean(r.tombstoned)]),
    [
      ["refs/heads/feat-a", false],
      ["refs/heads/main", false],
      ["refs/heads/removed", true],
    ],
  );
  assert.equal(withTomb.refs[2].deleted_at, "2026-12-26T03:00:00Z");

  // Prefix refs/pull/ still never leaks fork PR 43 even with include_tombstones=1.
  const pullsRefRes = await callApi(
    `/api/v1/${REPO}/refs?prefix=refs/pull/&include_tombstones=1`,
    r2,
  );
  assert.deepEqual(
    (await pullsRefRes.json()).refs.map((r) => r.name),
    ["refs/pull/42/head"],
  );
});

test("GET /api/v1/<owner>/<repo>/pulls handles missing/corrupt pulls.json, state filter, pagination, and single PR", async () => {
  // Oracle: IC-1 pulls list & single PR contract.
  const emptyR2 = makeR2({});
  const unavailRes = await callApi(`/api/v1/${REPO}/pulls`, emptyR2);
  assert.equal(unavailRes.status, 200);
  assert.deepEqual(await unavailRes.json(), {
    ok: true,
    repo: REPO,
    generated_at: null,
    stale: true,
    source: "unavailable",
    pulls: [],
    next_cursor: null,
  });

  const corruptR2 = makeR2({ [`${REPO}/pulls.json`]: "not-json" });
  const corruptRes = await callApi(`/api/v1/${REPO}/pulls`, corruptR2);
  assert.equal(corruptRes.status, 200);
  assert.equal((await corruptRes.json()).source, "unavailable");

  const r2 = makeR2({ [`${REPO}/pulls.json`]: samplePullsDoc() });

  // Open filter (default) with limit=1 pagination -> 103, then 101.
  const page1 = await (await callApi(`/api/v1/${REPO}/pulls?limit=1`, r2)).json();
  assert.equal(page1.source, "pulls_manifest");
  assert.equal(page1.stale, false);
  assert.deepEqual(
    page1.pulls.map((p) => p.number),
    [103],
  );
  assert.ok(page1.next_cursor);

  const page2 = await (
    await callApi(`/api/v1/${REPO}/pulls?limit=1&cursor=${encodeURIComponent(page1.next_cursor)}`, r2)
  ).json();
  assert.deepEqual(
    page2.pulls.map((p) => p.number),
    [101],
  );
  assert.equal(page2.next_cursor, null);

  // Closed and all filters.
  const closed = await (await callApi(`/api/v1/${REPO}/pulls?state=closed`, r2)).json();
  assert.deepEqual(
    closed.pulls.map((p) => p.number),
    [102],
  );
  const all = await (await callApi(`/api/v1/${REPO}/pulls?state=all`, r2)).json();
  assert.deepEqual(
    all.pulls.map((p) => p.number),
    [103, 102, 101],
  );
  // Non-string label stripped during normalization.
  const pr101 = all.pulls.find((p) => p.number === 101);
  assert.deepEqual(pr101.labels, ["priority/high"]);

  // Single PR lookup happy path.
  const singleRes = await callApi(`/api/v1/${REPO}/pulls/102`, r2);
  assert.equal(singleRes.status, 200);
  const single = await singleRes.json();
  assert.equal(single.ok, true);
  assert.equal(single.number, 102);
  assert.equal(single.merged, true);
  assert.equal(single.is_fork, true);
  assert.equal(single.stale, false);
  assert.equal(single.generated_at, "2026-12-26T03:55:00.000Z");
  assert.equal(single.source_provenance, "github-hosted-sync");

  // Single PR not found -> 404 with freshness metadata.
  const missingPr = await callApi(`/api/v1/${REPO}/pulls/999`, r2);
  assert.equal(missingPr.status, 404);
  assert.equal((await missingPr.json()).error, "pull_not_found");

  // Single PR when pulls.json absent -> 404 with stale: true.
  const unavailSingle = await callApi(`/api/v1/${REPO}/pulls/101`, emptyR2);
  assert.equal(unavailSingle.status, 404);
  const unavailSingleBody = await unavailSingle.json();
  assert.equal(unavailSingleBody.stale, true);
  assert.equal(unavailSingleBody.source_provenance, "unavailable");
});

test("fail-closed validation rejects traversal, bad params, and non-GET methods without touching R2", async () => {
  // Oracle: strict input validation & zero R2 key injection.
  const r2 = makeR2({});

  const traversalCases = [
    ["https://git.security.cab/api/v1/../developing-today/code/status", 404], // WHATWG Request() normalizes ..
    ["https://git.security.cab/api/v1/%2e%2e/code/status", 404], // WHATWG Request() normalizes %2e%2e
    ["https://git.security.cab/api/v1/developing-today/code%2ffoo/status", 400],
    ["https://git.security.cab/api/v1/developing-today/code\\bar/status", 404], // WHATWG Request() normalizes \ to /
  ];
  for (const [raw, expectedStatus] of traversalCases) {
    assert.equal(hasUnsafePathChars(raw), true, `expected unsafe path: ${raw}`);
    const res = await worker.fetch(new Request(raw), { REHOST: r2 });
    assert.equal(res.status, expectedStatus, `expected ${expectedStatus} for ${raw}`);
  }
  // Unnormalized raw URL passed without WHATWG Request() pre-normalization is rejected 400.
  const rawRes = await worker.fetch(
    { method: "GET", url: "https://git.security.cab/api/v1/%2e%2e/code/status" },
    { REHOST: r2 },
  );
  assert.equal(rawRes.status, 400);

  const badRequests = [
    `/api/v1/${REPO}/refs?limit=0`,
    `/api/v1/${REPO}/refs?limit=501`,
    `/api/v1/${REPO}/refs?limit=10abc`,
    `/api/v1/${REPO}/refs?limit=-1`,
    `/api/v1/${REPO}/refs?cursor=not-valid!!!`,
    `/api/v1/${REPO}/refs?cursor=${btoa("{}").replace(/=+$/, "")}`,
    `/api/v1/${REPO}/refs?include_tombstones=maybe`,
    `/api/v1/${REPO}/refs?prefix=${"a".repeat(513)}`,
    `/api/v1/${REPO}/pulls?state=merged`,
    `/api/v1/${REPO}/pulls?limit=0`,
    `/api/v1/${REPO}/pulls?limit=101`,
    `/api/v1/${REPO}/pulls?cursor=bad`,
    `/api/v1/${REPO}/pulls/0`,
    `/api/v1/${REPO}/pulls/-5`,
    `/api/v1/${REPO}/pulls/01`,
    `/api/v1/${REPO}/pulls/abc`,
    `/api/v1/${REPO}/pulls/1.2`,
  ];
  for (const path of badRequests) {
    const res = await worker.fetch(new Request(`https://git.security.cab${path}`), { REHOST: r2 });
    assert.equal(res.status, 400, `expected 400 for ${path}`);
    assert.equal((await res.json()).ok, false);
  }
  assert.equal(r2.calls.length, 0, "invalid requests must not touch R2");

  const postRes = await worker.fetch(new Request("https://git.security.cab/api/v1/repos", { method: "POST" }), {
    REHOST: r2,
  });
  assert.equal(postRes.status, 405);
});

test("computeFreshness exact clock boundaries and provenance defaults", () => {
  // Oracle: IC-1 staleness formula.
  const base = Date.parse("2026-12-26T00:00:00.000Z");

  // github-hosted-sync defaults to 3600s.
  const syncDoc = { generated_at: "2026-12-26T00:00:00.000Z", source_provenance: "github-hosted-sync" };
  assert.equal(computeFreshness(syncDoc, base + 3600 * 1000).stale, false);
  assert.equal(computeFreshness(syncDoc, base + 3600 * 1000 + 1).stale, true);

  // daily/unset defaults to 93600s.
  const dailyDoc = { generated_at: "2026-12-26T00:00:00.000Z" };
  assert.equal(computeFreshness(dailyDoc, base + 93600 * 1000).stale, false);
  assert.equal(computeFreshness(dailyDoc, base + 93600 * 1000 + 1).stale, true);
  assert.equal(computeFreshness(dailyDoc, base).source_provenance, "github-hosted-daily");

  // Invalid / missing timestamp is always stale.
  assert.equal(computeFreshness({}, base).stale, true);
  assert.equal(computeFreshness({ generated_at: "not-a-date" }, base).stale, true);
  assert.equal(computeFreshness({ generated_at: "not-a-date" }, base).age_seconds, null);

  // Future timestamp clamps age_seconds to 0 and is fresh.
  const future = computeFreshness({ generated_at: "2026-12-26T00:05:00.000Z" }, base);
  assert.equal(future.age_seconds, 0);
  assert.equal(future.stale, false);
});

test("property: randomized ref pagination is complete, duplicate-free, sorted, and prefix-exact (300 cases)", async () => {
  // Oracle: mathematical set equality + strict ascending order against reference filter/sort.
  const rng = makeSeededRng(0x32234f14);
  const prefixes = ["", "refs/", "refs/heads/", "refs/tags/", "refs/pull/"];

  for (let trial = 0; trial < 300; trial += 1) {
    const n = Math.floor(rng() * 35);
    const refs = [];
    for (let i = 0; i < n; i += 1) {
      const group = ["heads", "tags", "pull"][Math.floor(rng() * 3)];
      const name = `refs/${group}/r-${String(Math.floor(rng() * 999)).padStart(3, "0")}-${i}`;
      const oid = `${trial.toString(16).padStart(8, "0")}${i.toString(16).padStart(32, "0")}`;
      refs.push({ name, oid, fork: rng() < 0.15 });
    }
    const r2 = makeR2({
      [`${REPO}/refs.json`]: sampleRefsDoc({ refs, tombstones: [] }),
    });
    const prefix = prefixes[Math.floor(rng() * prefixes.length)];
    const limit = 1 + Math.floor(rng() * 7);

    const expected = refs
      .filter((r) => !r.fork && r.name.startsWith(prefix))
      .map((r) => r.name)
      .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

    const actual = [];
    let cursor = null;
    let guard = 0;
    do {
      guard += 1;
      assert.ok(guard <= n + 2, "pagination failed to terminate");
      const qs = new URLSearchParams({ prefix, limit: String(limit) });
      if (cursor) qs.set("cursor", cursor);
      const body = await (await callApi(`/api/v1/${REPO}/refs?${qs}`, r2)).json();
      assert.equal(body.ok, true);
      assert.ok(body.refs.length <= limit);
      actual.push(...body.refs.map((r) => r.name));
      cursor = body.next_cursor;
    } while (cursor !== null);

    assert.deepEqual(actual, expected, `trial ${trial}: prefix=${prefix} limit=${limit}`);
  }
});

test("property: randomized staleness boundary invariant (500 cases)", () => {
  // Oracle: IC-1 formula stale === ((nowMs - Date.parse(generated_at)) / 1000 > threshold).
  const rng = makeSeededRng(0x32234f15);
  const baseMs = Date.parse("2026-01-01T00:00:00.000Z");
  const provs = ["github-hosted-sync", "github-hosted-daily", "manual", undefined];

  for (let i = 0; i < 500; i += 1) {
    const prov = provs[Math.floor(rng() * provs.length)];
    const explicit = rng() < 0.5 ? Math.floor(rng() * 100000) : undefined;
    const genOffsetMs = Math.floor(rng() * 200000 * 1000);
    const nowOffsetMs = Math.floor(rng() * 200000 * 1000);
    const generatedAt = new Date(baseMs + genOffsetMs).toISOString();
    const nowMs = baseMs + nowOffsetMs;

    const doc = { generated_at: generatedAt };
    if (prov !== undefined) doc.source_provenance = prov;
    if (explicit !== undefined) doc.stale_after_seconds = explicit;

    const expectedThreshold = explicit !== undefined ? explicit : prov === "github-hosted-sync" ? 3600 : 93600;
    const expectedStale = (nowMs - Date.parse(generatedAt)) / 1000 > expectedThreshold;
    const result = computeFreshness(doc, nowMs);

    assert.equal(result.stale_after_seconds, expectedThreshold);
    assert.equal(result.stale, expectedStale);
    assert.ok(result.age_seconds >= 0);
  }
});

test("property: randomized PR pagination completeness and state filtering (200 cases)", async () => {
  // Oracle: descending PR number order, exact state filter, duplicate-free completion.
  const rng = makeSeededRng(0x32234f16);
  const states = ["open", "closed", "all"];

  for (let trial = 0; trial < 200; trial += 1) {
    const n = Math.floor(rng() * 25);
    const pulls = [];
    for (let i = 0; i < n; i += 1) {
      pulls.push({
        number: i + 1,
        title: `PR ${i + 1}`,
        state: rng() < 0.5 ? "open" : "closed",
        draft: rng() < 0.2,
        merged: false,
      });
    }
    const r2 = makeR2({
      [`${REPO}/pulls.json`]: samplePullsDoc({ pulls }),
    });
    const state = states[Math.floor(rng() * states.length)];
    const limit = 1 + Math.floor(rng() * 6);
    const expected = pulls
      .filter((p) => state === "all" || p.state === state)
      .map((p) => p.number)
      .sort((a, b) => b - a);

    const actual = [];
    let cursor = null;
    let guard = 0;
    do {
      guard += 1;
      assert.ok(guard <= n + 2, "PR pagination failed to terminate");
      const qs = new URLSearchParams({ state, limit: String(limit) });
      if (cursor) qs.set("cursor", cursor);
      const body = await (await callApi(`/api/v1/${REPO}/pulls?${qs}`, r2)).json();
      assert.equal(body.ok, true);
      assert.ok(body.pulls.length <= limit);
      actual.push(...body.pulls.map((p) => p.number));
      cursor = body.next_cursor;
    } while (cursor !== null);

    assert.deepEqual(actual, expected, `trial ${trial}: state=${state} limit=${limit}`);
  }
});

test("M3 remediation: tombstones_count deduplicates, limit=01 rejected, oversized cursor rejected, %252f rejected", async () => {
  // Oracle: IC-1 hardened input validation and consistent tombstone counting.
  const docWithDupTombstones = sampleRefsDoc({
    tombstones: [
      { ref: "refs/heads/removed", deleted_at: "2026-12-26T03:00:00Z", last_oid: OID_DEL },
      { ref: "refs/heads/removed", deleted_at: "2026-12-26T03:01:00Z", last_oid: OID_DEL },
      { bad: "malformed-entry" },
      { ref: "refs/heads/other-removed", deleted_at: "2026-12-26T03:02:00Z", last_oid: OID_DEL },
    ],
  });
  const r2 = makeR2({
    [`${REPO}/refs.json`]: docWithDupTombstones,
    [`${REPO}/pulls.json`]: samplePullsDoc(),
  });

  const statusBody = await (await callApi(`/api/v1/${REPO}/status`, r2)).json();
  assert.equal(statusBody.tombstones_count, 2);

  // Leading-zero limit rejected on both refs and pulls.
  for (const path of [
    `/api/v1/${REPO}/refs?limit=01`,
    `/api/v1/${REPO}/refs?limit=007`,
    `/api/v1/${REPO}/refs?limit=0`,
    `/api/v1/${REPO}/pulls?limit=01`,
  ]) {
    const res = await callApi(path, r2);
    assert.equal(res.status, 400, path);
    assert.equal((await res.json()).error, "invalid_limit");
  }

  // Oversized cursor (> 2048 chars) rejected cleanly before atob().
  const hugeCursor = "A".repeat(2049);
  for (const path of [
    `/api/v1/${REPO}/refs?cursor=${hugeCursor}`,
    `/api/v1/${REPO}/pulls?cursor=${hugeCursor}`,
  ]) {
    const res = await callApi(path, r2);
    assert.equal(res.status, 400, path);
    assert.equal((await res.json()).error, "invalid_cursor");
  }

  // Double- and arbitrary-depth-encoded path traversal characters rejected with 400.
  assert.equal(hasUnsafePathChars(`https://git.security.cab/${REPO}/refs%252f..`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/${REPO}/refs%25252f`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/${REPO}/refs%2525252E`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/a%252eb/code`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/a%255cb/code`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/a%25255cb/code`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/a%2500b/code`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/a%252500b/code`), true);
  assert.equal(hasUnsafePathChars(`https://git.security.cab/${REPO}/refs?q=%25252f`), false);
  const dblRes = await callApi(`/api/v1/${REPO}/refs%252fmain`, r2);
  assert.equal(dblRes.status, 400);
  const tripleRes = await callApi(`/api/v1/${REPO}/refs%25252fmain`, r2);
  assert.equal(tripleRes.status, 400);
});

function samplePullMetaDoc(overrides = {}) {
  return {
    version: 1,
    repo: REPO,
    number: 101,
    visibility: "public",
    head_sha: OID_FEAT,
    completeness: "complete",
    source_provenance: "github-hosted-sync",
    stale_after_seconds: 3600,
    generated_at: "2026-12-26T03:57:00.000Z",
    comments: [
      {
        id: 1001,
        kind: "issue",
        body: "First comment (edited)",
        author: "alice",
        html_url: "https://github.com/developing-today/code/pull/101#issuecomment-1001",
        created_at: "2026-12-26T03:00:00Z",
        updated_at: "2026-12-26T03:10:00Z",
        deleted: false,
      },
      {
        id: 1002,
        kind: "issue",
        body: "Deleted secret comment",
        author: "bob",
        html_url: "https://github.com/developing-today/code/pull/101#issuecomment-1002",
        created_at: "2026-12-26T03:05:00Z",
        updated_at: "2026-12-26T03:06:00Z",
        deleted: true,
        deleted_at: "2026-12-26T03:06:00Z",
      },
      {
        id: 2001,
        kind: "review",
        body: "Inline nit here",
        author: "carol",
        html_url: "https://github.com/developing-today/code/pull/101#discussion_r2001",
        path: "src/api.js",
        line: 42,
        side: "RIGHT",
        commit_id: OID_FEAT,
        in_reply_to_id: null,
        thread_id: "thread-2001",
        thread_resolved: true,
        created_at: "2026-12-26T03:15:00Z",
        updated_at: "2026-12-26T03:15:00Z",
        deleted: false,
      },
      {
        id: 2002,
        kind: "review",
        body: "Fixed, thanks!",
        author: "alice",
        html_url: "https://github.com/developing-today/code/pull/101#discussion_r2002",
        path: "src/api.js",
        line: 42,
        side: "RIGHT",
        commit_id: OID_FEAT,
        in_reply_to_id: 2001,
        thread_id: "thread-2001",
        thread_resolved: true,
        created_at: "2026-12-26T03:20:00Z",
        updated_at: "2026-12-26T03:20:00Z",
        deleted: false,
      },
    ],
    reviews: [
      {
        id: 3001,
        state: "changes_requested",
        body: "Please add tests",
        author: "carol",
        commit_id: OID_MAIN,
        html_url: "https://github.com/developing-today/code/pull/101#pullrequestreview-3001",
        submitted_at: "2026-12-26T03:14:00Z",
        dismissed_at: "2026-12-26T03:30:00Z",
      },
      {
        id: 3002,
        state: "APPROVED",
        body: "LGTM",
        author: "dave",
        commit_id: OID_FEAT,
        html_url: "https://github.com/developing-today/code/pull/101#pullrequestreview-3002",
        submitted_at: "2026-12-26T03:40:00Z",
        dismissed_at: null,
      },
      {
        id: 3003,
        state: "COMMENTED",
        body: "deleted review",
        author: "eve",
        commit_id: OID_FEAT,
        submitted_at: "2026-12-26T03:45:00Z",
        deleted: true,
      },
    ],
    checks: [
      {
        id: "4001",
        source: "check_run",
        name: "unit-tests",
        app_slug: "github-actions",
        status: "completed",
        conclusion: "success",
        summary: "All 29 tests passed",
        details_url: "https://github.com/developing-today/code/actions/runs/1",
        started_at: "2026-12-26T03:50:00Z",
        completed_at: "2026-12-26T03:52:00Z",
        head_sha: OID_FEAT,
      },
      {
        id: "ci/lint",
        source: "status",
        name: "ci/lint",
        app_slug: null,
        status: "completed",
        conclusion: "success",
        summary: "Lint clean",
        details_url: "https://ci.example/lint/1",
        started_at: "2026-12-26T03:50:00Z",
        completed_at: "2026-12-26T03:51:00Z",
        head_sha: OID_FEAT,
      },
      {
        id: "4999",
        source: "check_run",
        name: "old-sha-check",
        app_slug: "github-actions",
        status: "completed",
        conclusion: "failure",
        summary: "Failed on older SHA",
        head_sha: OID_MAIN,
      },
    ],
    ...overrides,
  };
}

test("M2a (#32402): PR body/visibility normalization and non-public/private-fork 404 no-store exclusion", async () => {
  // Oracle: PR body_available distinguishes empty string from null; non-public PRs never leak.
  const r2 = makeR2({
    [`${REPO}/pulls.json`]: samplePullsDoc({
      pulls: [
        {
          number: 101,
          title: "Public PR with body",
          body: "Detailed PR description",
          visibility: "public",
          state: "open",
          head_sha: OID_FEAT,
        },
        {
          number: 102,
          title: "Public PR with empty body",
          body: "",
          visibility: "public",
          state: "open",
          head_sha: OID_MAIN,
        },
        {
          number: 103,
          title: "Private repo PR",
          body: "SECRET",
          visibility: "private",
          state: "open",
        },
        {
          number: 104,
          title: "Private fork PR",
          body: "SECRET FORK",
          visibility: "public",
          is_private_fork: true,
          state: "open",
        },
      ],
    }),
    [`${REPO}/pulls-meta/103.json`]: samplePullMetaDoc({ number: 103, visibility: "private" }),
    [`${REPO}/pulls-meta/104.json`]: samplePullMetaDoc({
      number: 104,
      visibility: "public",
      is_private_fork: true,
    }),
  });

  const list = await (await callApi(`/api/v1/${REPO}/pulls?state=all`, r2)).json();
  assert.deepEqual(
    list.pulls.map((p) => p.number),
    [102, 101],
  );
  const p101 = list.pulls.find((p) => p.number === 101);
  assert.equal(p101.body, "Detailed PR description");
  assert.equal(p101.body_available, true);
  assert.equal(p101.visibility, "public");
  const p102 = list.pulls.find((p) => p.number === 102);
  assert.equal(p102.body, "");
  assert.equal(p102.body_available, true);

  for (const num of [103, 104]) {
    const res = await callApi(`/api/v1/${REPO}/pulls/${num}`, r2);
    assert.equal(res.status, 404);
    assert.equal(res.headers.get("cache-control"), "no-store");
    for (const sub of ["comments", "reviews", "checks"]) {
      const subRes = await callApi(`/api/v1/${REPO}/pulls/${num}/${sub}`, r2);
      assert.equal(subRes.status, 404);
      assert.equal(subRes.headers.get("cache-control"), "no-store");
    }
  }
});

test("M2a (#32402): comments route filters kind/deleted, preserves edit/thread fields, and paginates", async () => {
  // Oracle: issue + review comments combined, deleted filtered out, thread/reply preserved, deterministic cursor pagination.
  const r2 = makeR2({
    [`${REPO}/pulls-meta/101.json`]: samplePullMetaDoc(),
  });

  const all = await (await callApi(`/api/v1/${REPO}/pulls/101/comments`, r2)).json();
  assert.equal(all.ok, true);
  assert.equal(all.completeness, "complete");
  assert.equal(all.stale, false);
  assert.equal(all.source, "pulls_meta_manifest");
  assert.deepEqual(
    all.comments.map((c) => c.id),
    [1001, 2001, 2002],
  );
  assert.equal(all.comments[0].edited, true);
  assert.equal(all.comments[1].edited, false);
  assert.equal(all.comments[1].thread_id, "thread-2001");
  assert.equal(all.comments[1].thread_resolved, true);
  assert.equal(all.comments[2].in_reply_to_id, 2001);

  const issueOnly = await (
    await callApi(`/api/v1/${REPO}/pulls/101/comments?kind=issue`, r2)
  ).json();
  assert.deepEqual(
    issueOnly.comments.map((c) => c.id),
    [1001],
  );

  const reviewOnly = await (
    await callApi(`/api/v1/${REPO}/pulls/101/comments?kind=review&limit=1`, r2)
  ).json();
  assert.deepEqual(
    reviewOnly.comments.map((c) => c.id),
    [2001],
  );
  assert.ok(reviewOnly.next_cursor);
  const reviewPage2 = await (
    await callApi(
      `/api/v1/${REPO}/pulls/101/comments?kind=review&limit=1&cursor=${encodeURIComponent(reviewOnly.next_cursor)}`,
      r2,
    )
  ).json();
  assert.deepEqual(
    reviewPage2.comments.map((c) => c.id),
    [2002],
  );
  assert.equal(reviewPage2.next_cursor, null);
});

test("M2a (#32402): reviews route and head-SHA-bound checks route with mismatch guard", async () => {
  // Oracle: reviews filter deleted and uppercase state; checks never present SHA A results as SHA B.
  const r2 = makeR2({
    [`${REPO}/pulls-meta/101.json`]: samplePullMetaDoc(),
  });

  const reviews = await (await callApi(`/api/v1/${REPO}/pulls/101/reviews`, r2)).json();
  assert.equal(reviews.ok, true);
  assert.equal(reviews.completeness, "complete");
  assert.deepEqual(
    reviews.reviews.map((r) => [r.id, r.state]),
    [
      [3001, "CHANGES_REQUESTED"],
      [3002, "APPROVED"],
    ],
  );
  assert.equal(reviews.reviews[0].dismissed_at, "2026-12-26T03:30:00Z");

  // Matching head SHA (full and short prefix) returns only checks bound to OID_FEAT.
  const checks = await (
    await callApi(`/api/v1/${REPO}/pulls/101/checks?head_sha=${OID_FEAT}`, r2)
  ).json();
  assert.equal(checks.head_sha_mismatch, false);
  assert.equal(checks.head_sha, OID_FEAT);
  assert.deepEqual(
    checks.checks.map((c) => c.id),
    ["4001", "ci/lint"],
  );

  const shortChecks = await (
    await callApi(`/api/v1/${REPO}/pulls/101/checks?head_sha=${OID_FEAT.slice(0, 7)}`, r2)
  ).json();
  assert.equal(shortChecks.head_sha_mismatch, false);
  assert.equal(shortChecks.checks.length, 2);

  // Mismatched head SHA sets head_sha_mismatch: true and returns empty checks.
  const mismatch = await (
    await callApi(`/api/v1/${REPO}/pulls/101/checks?head_sha=${OID_MAIN}`, r2)
  ).json();
  assert.equal(mismatch.ok, true);
  assert.equal(mismatch.head_sha_mismatch, true);
  assert.equal(mismatch.head_sha, OID_FEAT);
  assert.equal(mismatch.requested_head_sha, OID_MAIN);
  assert.deepEqual(mismatch.checks, []);
  assert.equal(mismatch.next_cursor, null);
});

test("M2a (#32402): unavailable/partial completeness states and fail-closed param validation", async () => {
  // Oracle: missing/corrupt pulls-meta returns completeness:unavailable, stale:true; invalid params return 400.
  const emptyR2 = makeR2({});
  for (const [sub, key] of [
    ["comments", "comments"],
    ["reviews", "reviews"],
    ["checks", "checks"],
  ]) {
    const body = await (await callApi(`/api/v1/${REPO}/pulls/101/${sub}`, emptyR2)).json();
    assert.equal(body.ok, true);
    assert.equal(body.completeness, "unavailable");
    assert.equal(body.stale, true);
    assert.equal(body.source, "unavailable");
    assert.deepEqual(body[key], []);
    assert.equal(body.next_cursor, null);
  }

  const partialR2 = makeR2({
    [`${REPO}/pulls-meta/101.json`]: samplePullMetaDoc({ completeness: "partial" }),
  });
  const partialBody = await (await callApi(`/api/v1/${REPO}/pulls/101/comments`, partialR2)).json();
  assert.equal(partialBody.completeness, "partial");

  const badPaths = [
    `/api/v1/${REPO}/pulls/101/comments?kind=bogus`,
    `/api/v1/${REPO}/pulls/101/comments?limit=0`,
    `/api/v1/${REPO}/pulls/101/comments?limit=101`,
    `/api/v1/${REPO}/pulls/101/comments?cursor=bad!!!`,
    `/api/v1/${REPO}/pulls/101/checks?head_sha=not-hex`,
    `/api/v1/${REPO}/pulls/101/checks?head_sha=abc12`,
    `/api/v1/${REPO}/pulls/0/comments`,
    `/api/v1/${REPO}/pulls/abc/reviews`,
  ];
  for (const p of badPaths) {
    const res = await callApi(p, emptyR2);
    assert.equal(res.status, 400, p);
  }
  assert.equal(emptyR2.calls.length, 3, "invalid requests must not touch R2");
});

test("M2a (#32402) property: randomized PR comment pagination is complete and duplicate-free (150 cases)", async () => {
  // Oracle: ascending (created_at, id) order, deleted filtered out, exact kind filter.
  const rng = makeSeededRng(0x32402a01);
  const kinds = ["all", "issue", "review"];

  for (let trial = 0; trial < 150; trial += 1) {
    const n = Math.floor(rng() * 25);
    const comments = [];
    for (let i = 0; i < n; i += 1) {
      const minute = String(Math.floor(rng() * 60)).padStart(2, "0");
      comments.push({
        id: 5000 + i,
        kind: rng() < 0.5 ? "issue" : "review",
        body: `c-${i}`,
        created_at: `2026-12-26T03:${minute}:00Z`,
        updated_at: `2026-12-26T03:${minute}:00Z`,
        deleted: rng() < 0.2,
      });
    }
    const r2 = makeR2({
      [`${REPO}/pulls-meta/101.json`]: samplePullMetaDoc({ comments }),
    });
    const kind = kinds[Math.floor(rng() * kinds.length)];
    const limit = 1 + Math.floor(rng() * 5);
    const expected = comments
      .filter((c) => !c.deleted && (kind === "all" || c.kind === kind))
      .sort((a, b) => {
        if (a.created_at < b.created_at) return -1;
        if (a.created_at > b.created_at) return 1;
        const sa = String(a.id);
        const sb = String(b.id);
        return sa < sb ? -1 : sa > sb ? 1 : 0;
      })
      .map((c) => c.id);

    const actual = [];
    let cursor = null;
    let guard = 0;
    do {
      guard += 1;
      assert.ok(guard <= n + 2, "comment pagination failed to terminate");
      const qs = new URLSearchParams({ kind, limit: String(limit) });
      if (cursor) qs.set("cursor", cursor);
      const body = await (await callApi(`/api/v1/${REPO}/pulls/101/comments?${qs}`, r2)).json();
      assert.equal(body.ok, true);
      assert.ok(body.comments.length <= limit);
      actual.push(...body.comments.map((c) => c.id));
      cursor = body.next_cursor;
    } while (cursor !== null);

    assert.deepEqual(actual, expected, `trial ${trial}: kind=${kind} limit=${limit}`);
  }
});

