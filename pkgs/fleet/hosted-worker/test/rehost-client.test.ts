// Tests for F26 replica freshness client (src/rehost-client.ts, #32234 / #32235).
// Oracle: Interface Contract IC-1 (PROJECT.md) — status, refs, and pulls JSON
// shapes, conservative staleness rule, and graceful offline degradation without
// throwing on unreachable/503/timeout/invalid responses.

import assert from "node:assert/strict";
import { test } from "node:test";
import { HttpRehostClient, UnavailableRehostClient } from "../src/rehost-client.ts";

const NOW_MS = Date.parse("2026-12-26T04:00:00.000Z");

function jsonRes(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

test("IC-1 oracle: parses live status manifest and marks fresh", async () => {
  const client = new HttpRehostClient("https://git.security.cab", {
    now: () => NOW_MS,
    fetchFn: async (url) => {
      assert.equal(url, "https://git.security.cab/api/v1/developing-today/code/status");
      return jsonRes(200, {
        ok: true,
        repo: "developing-today/code",
        read_only: true,
        offline_mode: false,
        generation_id: "gen-1",
        head_ref: "refs/heads/main",
        head: "a".repeat(40),
        generated_at: "2026-12-26T03:58:00.000Z",
        age_seconds: 120,
        stale_after_seconds: 3600,
        stale: false,
        refs_count: 319,
        heads_count: 223,
        tags_count: 96,
        pull_refs_count: 12,
        tombstones_count: 1,
        source_provenance: "github-hosted-sync",
        pack_bytes: 123456,
        incremental: true,
      });
    },
  });

  const res = await client.getStatus("developing-today/code");
  assert.equal(res.available, true);
  assert.equal(res.stale, false);
  assert.equal(res.read_only, true);
  assert.equal(res.error, null);
  assert.equal(res.status?.generation_id, "gen-1");
  assert.equal(res.status?.incremental, true);
  assert.equal(res.status?.pull_refs_count, 12);
});

test("IC-1 oracle: staleness boundary flips to stale=true when age exceeds stale_after_seconds", async () => {
  const client = new HttpRehostClient("https://git.security.cab", {
    now: () => NOW_MS,
    fetchFn: async () =>
      jsonRes(200, {
        ok: true,
        repo: "developing-today/code",
        generated_at: "2026-12-26T02:59:59.000Z", // 3601s old
        stale_after_seconds: 3600,
        stale: false, // server claims fresh, client oracle recomputes stale conservatively
      }),
  });

  const res = await client.getStatus("developing-today/code");
  assert.equal(res.available, true);
  assert.equal(res.stale, true);
  assert.equal(res.status?.stale, true);
});

test("IC-1 oracle: unreachable, 503, 404, timeout, and corrupt JSON degrade gracefully without throwing", async () => {
  const cases: {
    name: string;
    fetchFn: (url: string, init?: RequestInit) => Promise<Response>;
    expectedErr: string;
  }[] = [
    {
      name: "network error",
      fetchFn: async () => {
        throw new TypeError("fetch failed");
      },
      expectedErr: "rehost_unreachable",
    },
    {
      name: "503 manifest unavailable",
      fetchFn: async () => jsonRes(503, { ok: false, error: "manifest_unavailable", stale: true, read_only: true }),
      expectedErr: "rehost_unavailable_503",
    },
    {
      name: "404 repo not found",
      fetchFn: async () => jsonRes(404, { ok: false, error: "repo_not_found" }),
      expectedErr: "rehost_not_found",
    },
    {
      name: "timeout abort",
      fetchFn: async () => {
        const err = new Error("aborted");
        err.name = "AbortError";
        throw err;
      },
      expectedErr: "rehost_timeout",
    },
    {
      name: "invalid JSON",
      fetchFn: async () => new Response("not-json", { status: 200 }),
      expectedErr: "rehost_invalid_json",
    },
    {
      name: "mismatched repo schema",
      fetchFn: async () => jsonRes(200, { ok: true, repo: "other/repo", stale: false }),
      expectedErr: "rehost_invalid_status_schema",
    },
  ];

  for (const c of cases) {
    const client = new HttpRehostClient("https://git.security.cab", { fetchFn: c.fetchFn, now: () => NOW_MS });
    const res = await client.getStatus("developing-today/code");
    assert.equal(res.available, false, c.name);
    assert.equal(res.stale, true, c.name);
    assert.equal(res.read_only, true, c.name);
    assert.equal(res.offline_mode, true, c.name);
    assert.equal(res.status, null, c.name);
    assert.equal(res.error, c.expectedErr, c.name);
  }
});

test("IC-1 oracle: getRefs, getPulls, getPull validate schema and keep read_only/offline_mode flags", async () => {
  const client = new HttpRehostClient("https://git.security.cab", {
    now: () => NOW_MS,
    fetchFn: async (url) => {
      if (url.includes("/refs")) {
        return jsonRes(200, {
          ok: true,
          repo: "developing-today/code",
          generation_id: "gen-2",
          generated_at: "2026-12-26T03:59:00Z",
          stale: false,
          refs: [{ name: "refs/heads/main", oid: "a".repeat(40), kind: "head" }],
          next_cursor: "c1",
        });
      }
      if (url.includes("/pulls/7")) {
        return jsonRes(200, {
          ok: true,
          generated_at: "2026-12-26T03:59:00Z",
          stale: true,
          source_provenance: "github-hosted-sync",
          pull: {
            number: 7,
            title: "Mirror PR",
            state: "open",
            draft: false,
            merged: false,
            merged_at: null,
            head_ref: "feat/m",
            head_sha: "b".repeat(40),
            head_repo: "developing-today/code",
            is_fork: false,
            base_ref: "main",
            labels: ["kind/feature"],
            author: "bot",
            html_url: "https://github.com/developing-today/code/pull/7",
            gh_updated_at: "2026-12-26T03:55:00Z",
          },
        });
      }
      return jsonRes(200, {
        ok: true,
        repo: "developing-today/code",
        generated_at: "2026-12-26T03:59:00Z",
        stale: false,
        source: "pulls_manifest",
        pulls: [
          {
            number: 7,
            title: "Mirror PR",
            state: "open",
            draft: false,
            merged: false,
            merged_at: null,
            head_ref: "feat/m",
            head_sha: "b".repeat(40),
            head_repo: "developing-today/code",
            is_fork: false,
            base_ref: "main",
            labels: [],
            author: "bot",
            html_url: "https://github.com/developing-today/code/pull/7",
            gh_updated_at: "2026-12-26T03:55:00Z",
          },
        ],
        next_cursor: null,
      });
    },
  });

  const refs = await client.getRefs("developing-today/code", { prefix: "refs/heads/", limit: 50 });
  assert.equal(refs.available, true);
  assert.equal(refs.read_only, true);
  assert.equal(refs.offline_mode, true);
  assert.equal(refs.refs[0]?.name, "refs/heads/main");
  assert.equal(refs.next_cursor, "c1");

  const pulls = await client.getPulls("developing-today/code", { state: "open" });
  assert.equal(pulls.available, true);
  assert.equal(pulls.source, "pulls_manifest");
  assert.equal(pulls.pulls[0]?.number, 7);

  const detail = await client.getPull("developing-today/code", 7);
  assert.equal(detail.available, true);
  assert.equal(detail.stale, true);
  assert.equal(detail.pull?.title, "Mirror PR");
});

test("IC-1 oracle: invalid repo path traversal rejected and UnavailableRehostClient degrades cleanly", async () => {
  const client = new HttpRehostClient("https://git.security.cab", {
    fetchFn: async () => {
      throw new Error("must not call fetch for invalid repo");
    },
  });
  const bad = await client.getStatus("../etc/passwd");
  assert.equal(bad.available, false);
  assert.equal(bad.error, "invalid_repo");

  const unavail = new UnavailableRehostClient();
  const s = await unavail.getStatus("developing-today/code");
  assert.equal(s.available, false);
  assert.equal(s.stale, true);
  assert.equal(s.read_only, true);
  assert.equal(s.offline_mode, true);
});
