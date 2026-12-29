// Tests for F23, F24, F25 on AppRotationGitHubWriter & FixtureGitHubWriter (#32235).
// Oracles:
//   - GitHub REST API v2022-11-28 contract (pagination Link headers, ETag/304,
//     Retry-After / X-RateLimit-Reset headers, merge API sha guard).
//   - IC-3 / #8887 safety invariants: soft rate-limits rotate & back off; hard
//     refusals (401, marker-less 403, 422) NEVER rotate credentials; repo-
//     scoped read 404s DO rotate (#32398: visibility is per-installation in
//     the two-org production rotation) and an all-installations 404 on a
//     list read is an error (repo_not_visible), never a silent empty page;
//     protected labels and changed head SHAs refuse merges (409); ambiguous
//     writes trigger post-write readback; workflow dispatch enforces allowlist
//     and secret/shell input guards; log summaries redact secrets and cap bytes.

import assert from "node:assert/strict";
import { test } from "node:test";
import type { GitHubAppConfig, GitHubCredentialPoolConfig } from "../src/config.ts";
import {
  ALLOWLISTED_WORKFLOWS,
  AppRotationGitHubWriter,
  FixtureGitHubWriter,
  KvEtagCache,
  MAX_LOG_EXCERPT_BYTES,
  MemoryEtagCache,
  PROTECTED_LABELS,
  redactSecrets,
  type FetchFn,
} from "../src/github.ts";

const NOW_MS = Date.parse("2026-12-26T04:00:00.000Z");

const appKeyPair = await crypto.subtle.generateKey(
  {
    name: "RSASSA-PKCS1-v1_5",
    modulusLength: 2048,
    publicExponent: new Uint8Array([1, 0, 1]),
    hash: "SHA-256",
  },
  true,
  ["sign", "verify"],
);
const appPkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", appKeyPair.privateKey));

const config: GitHubAppConfig = {
  appId: "5612056",
  privateKeyPkcs8: appPkcs8,
  installationIds: [111, 222],
};

function jsonRes(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

function makeFakeFetch(
  handler: (installation: number, url: string, init: RequestInit) => Response | Promise<Response>,
  nowFn: () => number = () => NOW_MS,
): {
  fetchFn: FetchFn;
  calls: { installation: number; method: string; url: string; headers: Headers; body: string }[];
} {
  const calls: { installation: number; method: string; url: string; headers: Headers; body: string }[] = [];
  const tokenToInstall = new Map<string, number>();
  const fetchFn: FetchFn = async (url, init) => {
    const headers = new Headers(init.headers);
    const ex = /\/app\/installations\/(\d+)\/access_tokens$/.exec(url);
    if (ex) {
      const id = Number(ex[1]);
      const tok = `tok-${id}`;
      tokenToInstall.set(tok, id);
      return jsonRes(201, { token: tok, expires_at: new Date(nowFn() + 3600_000).toISOString() });
    }
    const auth = headers.get("authorization") ?? "";
    const tok = auth.replace(/^Bearer /, "");
    const installation = tokenToInstall.get(tok) ?? 0;
    const body = typeof init.body === "string" ? init.body : "";
    calls.push({ installation, method: init.method ?? "GET", url, headers, body });
    return handler(installation, url, init);
  };
  return { fetchFn, calls };
}

test("F23 oracle: paginated branches/PRs/issues, diff summary, and rate_limit", async () => {
  const { fetchFn } = makeFakeFetch((_inst, url) => {
    if (url.includes("/branches?")) {
      return jsonRes(
        200,
        [
          { name: "main", commit: { sha: "a".repeat(40) }, protected: true },
          { name: "feat/x", commit: { sha: "b".repeat(40) }, protected: false },
        ],
        {
          link: '<https://api.github.com/repos/o/r/branches?per_page=2&page=2>; rel="next"',
          "x-ratelimit-remaining": "4900",
          "x-ratelimit-limit": "5000",
          "x-ratelimit-reset": String(Math.floor(NOW_MS / 1000) + 1800),
          "x-ratelimit-used": "100",
        },
      );
    }
    if (url.includes("/pulls?")) {
      return jsonRes(200, [
        {
          number: 42,
          title: "Add feature",
          state: "open",
          draft: false,
          merged_at: null,
          head: { ref: "feat/x", sha: "b".repeat(40), repo: { full_name: "fork/r", fork: true } },
          base: { ref: "main", sha: "a".repeat(40), repo: { full_name: "o/r" } },
          labels: [{ name: "kind/feature" }],
          user: { login: "alice" },
          html_url: "https://github.com/o/r/pull/42",
          updated_at: "2026-12-26T03:00:00Z",
        },
      ]);
    }
    if (url.includes("/pulls/42/files")) {
      return jsonRes(200, [
        { filename: "src/a.ts", status: "modified", additions: 10, deletions: 2, changes: 12 },
        { filename: "src/b.ts", status: "added", additions: 50, deletions: 0, changes: 50 },
      ]);
    }
    if (url.includes("/issues?")) {
      return jsonRes(200, [
        { number: 1, html_url: "https://github.com/o/r/issues/1", body: "issue", title: "I1", state: "open" },
        {
          number: 42,
          html_url: "https://github.com/o/r/pull/42",
          body: "pr",
          pull_request: { url: "https://api.github.com/repos/o/r/pulls/42" },
        },
      ]);
    }
    if (url.endsWith("/rate_limit")) {
      return jsonRes(200, {
        resources: { core: { remaining: 4888, limit: 5000, used: 112, reset: Math.floor(NOW_MS / 1000) + 1200 } },
      });
    }
    return jsonRes(404, { message: "not found" });
  });

  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  const branches = await gh.listBranches("o/r", { perPage: 2, page: 1 });
  assert.equal(branches.items.length, 2);
  assert.equal(branches.hasNext, true);
  assert.equal(branches.meta.source, "github_live");
  assert.equal(branches.meta.stale, false);
  assert.equal(branches.meta.rateLimit?.remaining, 4900);

  const pulls = await gh.listPullRequests("o/r", { state: "open" });
  assert.equal(pulls.items.length, 1);
  assert.equal(pulls.items[0]?.number, 42);
  assert.equal(pulls.items[0]?.isFork, true);
  assert.equal(pulls.items[0]?.headRepo, "fork/r");
  assert.deepEqual(pulls.items[0]?.labels, ["kind/feature"]);

  const diff = await gh.getPullRequestDiffSummary("o/r", 42);
  assert.equal(diff.data?.filesCount, 2);
  assert.equal(diff.data?.additions, 60);
  assert.equal(diff.data?.deletions, 2);
  assert.equal(diff.data?.changes, 62);
  assert.equal(diff.data?.truncated, false);

  const issues = await gh.listIssues("o/r");
  assert.deepEqual(
    issues.items.map((i) => i.number),
    [1],
  ); // PR #42 filtered out

  const rl = await gh.getRateLimit();
  assert.equal(rl.remaining, 4888);
  assert.equal(rl.limit, 5000);
  assert.equal(rl.used, 112);
});

test("F23 oracle: ETag If-None-Match returns 304 github_cache (fresh) and rate-limit exhaustion falls back to stale cache", async () => {
  let mode: "live" | "not_modified" | "rate_limited" = "live";
  const cache = new MemoryEtagCache();
  const { fetchFn, calls } = makeFakeFetch(() => {
    if (mode === "live") {
      return jsonRes(200, [{ name: "main", commit: { sha: "c".repeat(40) }, protected: true }], {
        etag: '"etag-v1"',
        "x-ratelimit-remaining": "10",
        "x-ratelimit-limit": "5000",
      });
    }
    if (mode === "not_modified") {
      return new Response(null, {
        status: 304,
        headers: { "x-ratelimit-remaining": "10", "x-ratelimit-limit": "5000" },
      });
    }
    return jsonRes(429, { message: "secondary rate limit" }, { "retry-after": "60" });
  });

  const slept: number[] = [];
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS, {
    cache,
    sleepFn: async (ms) => {
      slept.push(ms);
    },
    maxBackoffMs: 2000,
  });

  const first = await gh.listBranches("o/r");
  assert.equal(first.meta.source, "github_live");
  assert.equal(first.meta.stale, false);
  assert.equal(first.meta.etag, '"etag-v1"');

  mode = "not_modified";
  const second = await gh.listBranches("o/r");
  assert.equal(calls[1]?.headers.get("if-none-match"), '"etag-v1"');
  assert.equal(second.meta.source, "github_cache");
  assert.equal(second.meta.stale, false);
  assert.equal(second.items[0]?.name, "main");

  mode = "rate_limited";
  const third = await gh.listBranches("o/r");
  assert.equal(third.meta.source, "github_cache");
  assert.equal(third.meta.stale, true);
  assert.equal(third.items[0]?.name, "main");
  assert.equal(slept.length, 0, "60s retry-after exceeds 2s maxBackoffMs cap so no blocking sleep");
});

test("F23 oracle: Retry-After / X-RateLimit-Reset rotates away from cooling installation", async () => {
  let clock = NOW_MS;
  const { fetchFn, calls } = makeFakeFetch(
    (inst) => {
      if (inst === 111) {
        return jsonRes(429, { message: "rate limit" }, { "retry-after": "120" });
      }
      return jsonRes(200, [{ name: "main", commit: { sha: "d".repeat(40) }, protected: true }]);
    },
    () => clock,
  );

  const gh = new AppRotationGitHubWriter(config, fetchFn, () => clock);
  const first = await gh.listBranches("o/r", { bypassCache: true });
  assert.equal(first.items.length, 1);
  assert.deepEqual(
    calls.map((c) => c.installation),
    [111, 222],
  );

  // While 111 is cooling, the next call goes straight to 222 first.
  clock += 10_000;
  calls.length = 0;
  await gh.listBranches("o/r", { bypassCache: true });
  assert.equal(calls[0]?.installation, 222);
});

test("F23 oracle: hard refusals (401, marker-less 403, 422) NEVER rotate credentials; read 404s rotate (#32398)", async () => {
  for (const status of [401, 403, 422]) {
    const { fetchFn, calls } = makeFakeFetch(() => jsonRes(status, { message: "Hard refusal" }));
    const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
    await assert.rejects(
      () => gh.listBranches("o/r", { bypassCache: true }),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, status);
        return true;
      },
    );
    assert.equal(calls.length, 1, `status ${status} must NOT rotate to installation 222`);
    assert.equal(calls[0]?.installation, 111);
  }

  // 404 rotates across installations (#32398): only when EVERY
  // installation answers 404 is the item read null.
  const { fetchFn, calls } = makeFakeFetch(() => jsonRes(404, { message: "Not Found" }));
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  const pr = await gh.getPullRequest("o/r", 999);
  assert.equal(pr.data, null);
  assert.deepEqual(
    calls.map((c) => c.installation),
    [111, 222],
    "404 must rotate through every installation before answering null",
  );

  // Hard 401/403/422 on writes also NEVER rotate
  for (const status of [401, 403, 422]) {
    const wr = makeFakeFetch(() => jsonRes(status, { message: "Forbidden" }));
    const w = new AppRotationGitHubWriter(config, wr.fetchFn, () => NOW_MS);
    await assert.rejects(
      () => w.postPullRequestComment("o/r", 1, "hi"),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, status);
        return true;
      },
    );
    assert.equal(wr.calls.length, 1, `write status ${status} must NOT rotate`);
  }
});

test("#32398: a 404 from one installation is not the answer for a repo another installation can see", async () => {
  // Installation 111 (org A) cannot see org B's repo; 222 can.
  const { fetchFn, calls } = makeFakeFetch((inst, url) => {
    if (inst === 111) return jsonRes(404, { message: "Not Found" });
    if (url.includes("/branches?")) {
      return jsonRes(200, [{ name: "main", commit: { sha: "f".repeat(40) }, protected: true }], {
        "x-ratelimit-remaining": "4999",
        "x-ratelimit-limit": "5000",
      });
    }
    if (url.endsWith("/pulls/7")) {
      return jsonRes(200, sampleRawPr({ number: 7, title: "Forks PR" }));
    }
    if (url.endsWith("/issues/3")) {
      return jsonRes(200, { number: 3, html_url: "https://github.com/o2/r2/issues/3", title: "I3", body: "b" });
    }
    return jsonRes(404, { message: "Not Found" });
  });
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);

  const branches = await gh.listBranches("o2/r2", { bypassCache: true });
  assert.equal(branches.items.length, 1);
  assert.equal(branches.items[0]?.name, "main");
  assert.equal(branches.meta.source, "github_live");
  assert.equal(branches.meta.rateLimit?.remaining, 4999);

  const pr = await gh.getPullRequest("o2/r2", 7, { bypassCache: true });
  assert.equal(pr.data?.title, "Forks PR");

  // The uncached rotation getter (item source) rotates on 404 too.
  const item = await gh.getItem("o2/r2", "issue", 3);
  assert.equal(item?.title, "I3");

  assert.ok(
    calls.every((c, i) => i % 2 === 0 || c.installation === 222),
    "each read retried on installation 222 after 111's 404",
  );
});

test("#32398: an all-installations 404 on a list read is repo_not_visible, never a silent empty page", async () => {
  const { fetchFn } = makeFakeFetch(() => jsonRes(404, { message: "Not Found" }));
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  for (const read of [
    () => gh.listBranches("ghost/repo", { bypassCache: true }),
    () => gh.listPullRequests("ghost/repo", { bypassCache: true }),
    () => gh.listIssues("ghost/repo", { bypassCache: true }),
  ]) {
    await assert.rejects(read, (err: unknown) => {
      assert.equal((err as { status?: number }).status, 404);
      assert.equal((err as { code?: string }).code, "repo_not_visible");
      return true;
    });
  }
  // Item reads keep their null contract after the full rotation 404s.
  const pr = await gh.getPullRequest("ghost/repo", 1, { bypassCache: true });
  assert.equal(pr.data, null);
  const item = await gh.getItem("ghost/repo", "issue", 1);
  assert.equal(item, null);
});

test("#32398 live-proof regression: every GitHub call carries a User-Agent (GitHub 403s UA-less requests)", async () => {
  // Oracle: GitHub's documented UA requirement, proven live
  // 2026-12-26 — the deployed Worker's token exchanges all failed
  // HTTP 403 "Request forbidden by administrative rules" because
  // the Workers runtime fetch sends no User-Agent. The writer's
  // fetch seam must set it on every call (exchange included: it
  // goes through the same wrapped fetchFn).
  const { fetchFn, calls } = makeFakeFetch(() =>
    jsonRes(200, [{ name: "main", commit: { sha: "a".repeat(40) }, protected: true }]),
  );
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  await gh.listBranches("o/r", { bypassCache: true });
  assert.ok(calls.length >= 1);
  for (const c of calls) {
    assert.equal(c.headers.get("user-agent"), "fleet-hosted");
  }
});

test("F23 oracle: 403 'Resource not accessible by integration' NEVER rotates on MCP reads or writes, while Retry-After 403 rotates", async () => {
  const rd = makeFakeFetch(() => jsonRes(403, { message: "Resource not accessible by integration" }));
  const reader = new AppRotationGitHubWriter(config, rd.fetchFn, () => NOW_MS);
  await assert.rejects(
    () => reader.getPullRequest("o/r", 5),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      return true;
    },
  );
  assert.equal(rd.calls.length, 1, "MCP read must NOT rotate on 403 Resource not accessible by integration");
  assert.equal(rd.calls[0]?.installation, 111);

  const wr = makeFakeFetch(() => jsonRes(403, { message: "Resource not accessible by integration" }));
  const writer = new AppRotationGitHubWriter(config, wr.fetchFn, () => NOW_MS);
  await assert.rejects(
    () => writer.postPullRequestComment("o/r", 5, "hi"),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      return true;
    },
  );
  assert.equal(wr.calls.length, 1, "MCP write must NOT rotate on 403 Resource not accessible by integration");
  assert.equal(wr.calls[0]?.installation, 111);

  // 403 with Retry-After header IS a rate-limit refusal and rotates cleanly
  const rl = makeFakeFetch((inst) =>
    inst === 111
      ? jsonRes(403, { message: "Please wait before retrying" }, { "retry-after": "30" })
      : jsonRes(200, [{ name: "main", commit: { sha: "a".repeat(40) }, protected: true }]),
  );
  const rlReader = new AppRotationGitHubWriter(config, rl.fetchFn, () => NOW_MS);
  const res = await rlReader.listBranches("o/r", { bypassCache: true });
  assert.equal(res.items.length, 1);
  assert.deepEqual(
    rl.calls.map((c) => c.installation),
    [111, 222],
  );
});

function sampleRawPr(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    number: 10,
    title: "Disposable test PR",
    body: "test",
    state: "open",
    draft: false,
    merged: false,
    merged_at: null,
    mergeable: true,
    mergeable_state: "clean",
    head: { ref: "feat/test", sha: "1".repeat(40), repo: { full_name: "o/r" } },
    base: { ref: "main", sha: "2".repeat(40), repo: { full_name: "o/r" } },
    labels: [],
    user: { login: "bot" },
    html_url: "https://github.com/o/r/pull/10",
    updated_at: "2026-12-26T04:00:00Z",
    ...overrides,
  };
}

test("F24 oracle: mergePullRequest succeeds on exact head SHA with post-write readback", async () => {
  let merged = false;
  let capturedMergeBody: Record<string, unknown> | null = null;
  const { fetchFn } = makeFakeFetch((_inst, url, init) => {
    if (init.method === "PUT" && url.endsWith("/pulls/10/merge")) {
      capturedMergeBody = JSON.parse(String(init.body)) as Record<string, unknown>;
      merged = true;
      return jsonRes(200, { merged: true, sha: "9".repeat(40), message: "Pull Request successfully merged" });
    }
    if (url.endsWith("/pulls/10")) {
      return jsonRes(
        200,
        sampleRawPr({ merged, state: merged ? "closed" : "open", merged_at: merged ? "2026-12-26T04:01:00Z" : null }),
      );
    }
    return jsonRes(404, {});
  });

  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  const res = await gh.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40), mergeMethod: "squash" });
  assert.equal(res.merged, true);
  assert.equal(res.readbackConfirmed, true);
  assert.equal(capturedMergeBody?.["sha"], "1".repeat(40));
  assert.equal(capturedMergeBody?.["merge_method"], "squash");
});

test("F24 oracle: mergePullRequest refuses changed head SHA and every protected label (409)", async () => {
  // Changed head SHA
  const changed = makeFakeFetch(() =>
    jsonRes(200, sampleRawPr({ head: { ref: "feat", sha: "f".repeat(40), repo: { full_name: "o/r" } } })),
  );
  const ghChanged = new AppRotationGitHubWriter(config, changed.fetchFn, () => NOW_MS);
  await assert.rejects(
    () => ghChanged.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40) }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 409);
      assert.equal((err as { code?: string }).code, "head_sha_mismatch");
      return true;
    },
  );
  assert.equal(
    changed.calls.some((c) => c.method === "PUT"),
    false,
  );

  // Every protected label
  for (const label of PROTECTED_LABELS) {
    const labeled = makeFakeFetch(() => jsonRes(200, sampleRawPr({ labels: [{ name: label }] })));
    const ghLabeled = new AppRotationGitHubWriter(config, labeled.fetchFn, () => NOW_MS);
    await assert.rejects(
      () => ghLabeled.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40) }),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, 409);
        assert.equal((err as { code?: string }).code, "protected_label");
        assert.ok((err as Error).message.includes(label));
        return true;
      },
    );
    assert.equal(
      labeled.calls.some((c) => c.method === "PUT"),
      false,
    );
  }

  // Draft PR refused
  const draft = makeFakeFetch(() => jsonRes(200, sampleRawPr({ draft: true })));
  const ghDraft = new AppRotationGitHubWriter(config, draft.fetchFn, () => NOW_MS);
  await assert.rejects(
    () => ghDraft.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40) }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 409);
      assert.equal((err as { code?: string }).code, "pr_not_mergeable");
      return true;
    },
  );
});

test("F24 oracle: ambiguous 5xx/network merge triggers post-write readback confirmation", async () => {
  // Case 1: merge actually landed despite 502
  let reads = 0;
  const landed = makeFakeFetch((_inst, _url, init) => {
    if (init.method === "PUT") return jsonRes(502, { message: "bad gateway" });
    reads += 1;
    const isMerged = reads >= 2;
    return jsonRes(200, sampleRawPr({ merged: isMerged, state: isMerged ? "closed" : "open" }));
  });
  const ghLanded = new AppRotationGitHubWriter(config, landed.fetchFn, () => NOW_MS);
  const confirmed = await ghLanded.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40) });
  assert.equal(confirmed.merged, true);
  assert.equal(confirmed.readbackConfirmed, true);
  assert.equal(reads, 2);

  // Case 2: network drop and readback shows NOT merged => github_merge_ambiguous
  const dropped = makeFakeFetch((_inst, _url, init) => {
    if (init.method === "PUT") throw new TypeError("network reset");
    return jsonRes(200, sampleRawPr({ merged: false }));
  });
  const ghDropped = new AppRotationGitHubWriter(config, dropped.fetchFn, () => NOW_MS);
  await assert.rejects(
    () => ghDropped.mergePullRequest("o/r", 10, { expectedHeadSha: "1".repeat(40) }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 502);
      assert.equal((err as { code?: string }).code, "github_merge_ambiguous");
      return true;
    },
  );
});

test("F25 oracle: dispatchWorkflow allows only allowlisted workflows and rejects secrets/shell inputs", async () => {
  const { fetchFn, calls } = makeFakeFetch(() => new Response(null, { status: 204 }));
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);

  for (const wf of ALLOWLISTED_WORKFLOWS) {
    const res = await gh.dispatchWorkflow("o/r", { workflowId: wf, ref: "main" });
    assert.equal(res.dispatched, true);
    assert.equal(res.workflowId, wf);
  }
  assert.equal(calls.length, ALLOWLISTED_WORKFLOWS.length);

  // Non-allowlisted workflow refused before any network call
  calls.length = 0;
  await assert.rejects(
    () => gh.dispatchWorkflow("o/r", { workflowId: "arbitrary-deploy.yml", ref: "main" }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      assert.equal((err as { code?: string }).code, "workflow_not_allowlisted");
      return true;
    },
  );
  assert.equal(calls.length, 0);

  // Secret input key refused
  await assert.rejects(
    () => gh.dispatchWorkflow("o/r", { workflowId: "fleet-command.yml", ref: "main", inputs: { api_token: "abc" } }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      assert.equal((err as { code?: string }).code, "workflow_input_forbidden");
      return true;
    },
  );

  // Command injection input refused
  await assert.rejects(
    () =>
      gh.dispatchWorkflow("o/r", { workflowId: "fleet-command.yml", ref: "main", inputs: { target: "a; rm -rf /" } }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      assert.equal((err as { code?: string }).code, "workflow_input_forbidden");
      return true;
    },
  );

  // Concatenated secret-named keys and ${...} expansion refused (Challenger 2 #8 & R2)
  for (const key of [
    "GHTOKEN",
    "GITHUBTOKEN",
    "AUTHTOKEN",
    "APISECRET",
    "CLIENTSECRET",
    "OAUTHTOKEN",
    "SESSIONCOOKIE",
    "MYTOKEN",
    "SECRETKEY",
    "APITOKEN",
    "APIKEY",
    "PRIVATEKEY",
    "CREDENTIAL",
    "PASSWD",
    "ACCESSKEY",
  ]) {
    await assert.rejects(
      () => gh.dispatchWorkflow("o/r", { workflowId: "fleet-command.yml", ref: "main", inputs: { [key]: "value" } }),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, 403, `key ${key}`);
        assert.equal((err as { code?: string }).code, "workflow_input_forbidden", `key ${key}`);
        return true;
      },
    );
  }
  for (const val of ["${IFS}id", "\uff04(id)", "a\x0bb", "a\x0cb", "a\u2028b", "a\u2029b"]) {
    await assert.rejects(
      () => gh.dispatchWorkflow("o/r", { workflowId: "fleet-command.yml", ref: "main", inputs: { target: val } }),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, 403, `val ${JSON.stringify(val)}`);
        assert.equal((err as { code?: string }).code, "workflow_input_forbidden", `val ${JSON.stringify(val)}`);
        return true;
      },
    );
  }
});

test("regression(Challenger 2 #11): mergePullRequest refuses whitespace-padded protected labels", async () => {
  const { fetchFn, calls } = makeFakeFetch(() => jsonRes(200, sampleRawPr({ labels: [{ name: " held " }] })));
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  await assert.rejects(
    () => gh.mergePullRequest("o/r", 88, { expectedHeadSha: "1".repeat(40) }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 409);
      assert.equal((err as { code?: string }).code, "protected_label");
      return true;
    },
  );
  assert.equal(
    calls.some((c) => c.method === "PUT"),
    false,
  );
});

test("F25 oracle: getWorkflowRunLogs bounds output and redacts tokens/secrets", async () => {
  const secretToken = "ghp_" + "A".repeat(36);
  const { fetchFn } = makeFakeFetch((_inst, url) => {
    if (url.endsWith("/actions/runs/555")) {
      return jsonRes(200, {
        id: 555,
        name: "fleet-hosted-worker-tests.yml",
        status: "completed",
        conclusion: "failure",
        head_sha: "a".repeat(40),
        head_branch: "main",
        html_url: "https://github.com/o/r/actions/runs/555",
        created_at: "2026-12-26T04:00:00Z",
        updated_at: "2026-12-26T04:02:00Z",
        event: "workflow_dispatch",
      });
    }
    if (url.includes("/actions/runs/555/jobs")) {
      return jsonRes(200, {
        jobs: [
          {
            name: `test-job token=${secretToken} ${"x".repeat(6000)}`,
            status: "completed",
            conclusion: "failure",
            steps: [{ name: "npm test", conclusion: "failure" }],
          },
        ],
      });
    }
    return jsonRes(404, {});
  });

  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  const logs = await gh.getWorkflowRunLogs("o/r", 555);
  assert.ok(logs);
  assert.equal(logs.truncated, true);
  assert.ok(new TextEncoder().encode(logs.excerpt).byteLength <= MAX_LOG_EXCERPT_BYTES + 4);
  assert.equal(logs.excerpt.includes(secretToken), false);
  assert.equal(redactSecrets(`Bearer ${"Z".repeat(30)}`), "Bearer [REDACTED]");
});

test("F23 oracle: KvEtagCache hashes keys to bounded length, serves 304 across isolates, and degrades on KV errors", async () => {
  const store = new Map<string, string>();
  const kv = {
    get: async (k: string) => store.get(k) ?? null,
    put: async (k: string, v: string) => {
      store.set(k, v);
    },
  };
  let callNum = 0;
  const { fetchFn } = makeFakeFetch(() => {
    callNum += 1;
    if (callNum === 1) {
      return jsonRes(200, [{ name: "main", commit: { sha: "e".repeat(40) }, protected: true }], { etag: '"kv-v1"' });
    }
    return new Response(null, { status: 304 });
  });

  // Two distinct AppRotationGitHubWriter instances share the KV cache.
  const w1 = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS, { cache: new KvEtagCache(kv) });
  const r1 = await w1.listBranches("o/r");
  assert.equal(r1.meta.source, "github_live");
  assert.equal(store.size, 1);
  const storedKey = [...store.keys()][0]!;
  assert.ok(storedKey.startsWith("gh_etag:") && storedKey.length === 8 + 64);

  const w2 = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS, { cache: new KvEtagCache(kv) });
  const r2 = await w2.listBranches("o/r");
  assert.equal(r2.meta.source, "github_cache");
  assert.equal(r2.meta.stale, false);
  assert.equal(r2.items[0]?.name, "main");

  // Broken KV degrades silently to cache miss without failing live reads
  const brokenKv = {
    get: async () => {
      throw new Error("kv down");
    },
    put: async () => {
      throw new Error("kv down");
    },
  };
  const cache = new KvEtagCache(brokenKv);
  assert.equal(await cache.get("https://api.github.com/repos/o/r/branches"), null);
  await cache.set("https://api.github.com/repos/o/r/branches", {
    etag: '"x"',
    status: 200,
    bodyText: "[]",
    linkHeader: null,
    cachedAtMs: NOW_MS,
    rateLimit: null,
  });
});

// --- #32361: ETag partitioning, strict non-rotation, extended MCP surface, and dispatch matching ---

function makePoolFetch(
  handler: (leg: string, url: string, init: RequestInit) => Response | Promise<Response>,
  nowFn: () => number = () => NOW_MS,
): {
  fetchFn: FetchFn;
  calls: { leg: string; method: string; url: string; headers: Headers; body: string }[];
} {
  const calls: { leg: string; method: string; url: string; headers: Headers; body: string }[] = [];
  const tokenToLeg = new Map<string, string>();
  const fetchFn: FetchFn = async (url, init) => {
    const headers = new Headers(init.headers);
    const auth = headers.get("authorization") ?? "";
    const ex = /\/app\/installations\/(\d+)\/access_tokens$/.exec(url);
    if (ex) {
      const payload = JSON.parse(
        atob(
          auth
            .replace(/^Bearer /, "")
            .split(".")[1]!
            .replace(/-/g, "+")
            .replace(/_/g, "/"),
        ),
      ) as { iss: string };
      const leg = `iss:${payload.iss}:inst:${ex[1]}`;
      const tok = `tok-${leg}`;
      tokenToLeg.set(tok, leg);
      return jsonRes(201, { token: tok, expires_at: new Date(nowFn() + 3600_000).toISOString() });
    }
    const tok = auth.replace(/^Bearer /, "");
    const leg = tokenToLeg.get(tok) ?? (tok === "ghp_personal_test_tok" ? "personal" : "unknown");
    calls.push({
      leg,
      method: init.method ?? "GET",
      url,
      headers,
      body: typeof init.body === "string" ? init.body : "",
    });
    return handler(leg, url, init);
  };
  return { fetchFn, calls };
}

test("#32361: ETag cache is partitioned by legKey so legA ETag/body is never reused for legB", async () => {
  const pool: GitHubCredentialPoolConfig = {
    order: ["fleet", "devtoday", "backup", "personal"],
    apps: [
      { slug: "fleet", appId: "1", privateKeyPkcs8: appPkcs8, installationIds: [111] },
      { slug: "devtoday", appId: "2", privateKeyPkcs8: appPkcs8, installationIds: [111] },
    ],
    personal: null,
  };
  const cache = new MemoryEtagCache();
  let fleetRateLimited = false;
  const { fetchFn, calls } = makePoolFetch((leg) => {
    if (leg === "iss:1:inst:111") {
      if (fleetRateLimited) {
        return jsonRes(429, { message: "rate limit" }, { "retry-after": "60" });
      }
      return jsonRes(200, [{ name: "fleet-branch", commit: { sha: "a".repeat(40) }, protected: true }], {
        etag: '"etag-fleet"',
      });
    }
    return jsonRes(200, [{ name: "devtoday-branch", commit: { sha: "b".repeat(40) }, protected: false }], {
      etag: '"etag-devtoday"',
    });
  });

  const gh = new AppRotationGitHubWriter(pool, fetchFn, () => NOW_MS, { cache });
  const r1 = await gh.listBranches("o/r");
  assert.equal(r1.items[0]?.name, "fleet-branch");
  assert.equal(r1.meta.identity?.legKey, "app:fleet:111");

  fleetRateLimited = true;
  calls.length = 0;
  const r2 = await gh.listBranches("o/r");
  assert.equal(r2.items[0]?.name, "devtoday-branch");
  assert.equal(r2.meta.identity?.legKey, "app:devtoday:111");
  const devtodayCall = calls.find((c) => c.leg === "iss:2:inst:111");
  assert.ok(devtodayCall);
  assert.equal(devtodayCall.headers.get("if-none-match"), null, "legB must NOT send legA ETag");
});

test("#32361: hard refusals (401, 403, Resource not accessible, 422, 405, 409) never rotate to devtoday/backup/personal", async () => {
  const pool: GitHubCredentialPoolConfig = {
    order: ["fleet", "devtoday", "backup", "personal"],
    apps: [
      { slug: "fleet", appId: "1", privateKeyPkcs8: appPkcs8, installationIds: [11] },
      { slug: "devtoday", appId: "2", privateKeyPkcs8: appPkcs8, installationIds: [22] },
      { slug: "backup", appId: "3", privateKeyPkcs8: appPkcs8, installationIds: [33] },
    ],
    personal: { token: "ghp_personal_test_tok", actor: "owner" },
  };
  const cases: { status: number; message: string }[] = [
    { status: 401, message: "Bad credentials" },
    { status: 403, message: "Forbidden" },
    { status: 403, message: "Resource not accessible by integration" },
    { status: 422, message: "Validation Failed" },
    { status: 405, message: "Method Not Allowed" },
    { status: 409, message: "Conflict" },
  ];
  for (const c of cases) {
    const wr = makePoolFetch(() => jsonRes(c.status, { message: c.message }));
    const gh = new AppRotationGitHubWriter(pool, wr.fetchFn, () => NOW_MS);
    await assert.rejects(
      () => gh.createIssue("o/r", { title: "test" }),
      (err: unknown) => {
        assert.equal((err as { status?: number }).status, c.status);
        return true;
      },
    );
    assert.equal(wr.calls.length, 1, `HTTP ${c.status} (${c.message}) must NOT rotate across pool`);
    assert.equal(wr.calls[0]?.leg, "iss:1:inst:11");
  }
});

test("#32361: extended GitHubMcpSurface reads, graph, artifacts, and mutations", async () => {
  const headSha = "1".repeat(40);
  const { fetchFn } = makePoolFetch((_leg, url, init) => {
    if (url.includes("/commits?")) {
      return jsonRes(200, [
        {
          sha: headSha,
          html_url: `https://github.com/o/r/commit/${headSha}`,
          commit: { message: "feat: pool", author: { name: "Alice", date: "2026-12-27T00:00:00Z" } },
          author: { login: "alice" },
          parents: [{ sha: "0".repeat(40) }],
        },
      ]);
    }
    if (url.endsWith(`/commits/${headSha}`)) {
      return jsonRes(200, {
        sha: headSha,
        html_url: `https://github.com/o/r/commit/${headSha}`,
        commit: { message: "feat: pool", author: { name: "Alice", date: "2026-12-27T00:00:00Z" } },
        author: { login: "alice" },
        parents: [],
        stats: { additions: 5, deletions: 1, total: 6 },
        files: [{ filename: "src/a.ts", status: "modified", additions: 5, deletions: 1, changes: 6 }],
      });
    }
    if (url.includes("/contents/src/a.ts")) {
      return jsonRes(200, {
        type: "file",
        path: "src/a.ts",
        sha: "2".repeat(40),
        size: 12,
        encoding: "base64",
        content: btoa("hello world\n"),
      });
    }
    if (url.endsWith("/issues/7")) {
      return jsonRes(200, {
        number: 7,
        title: "Issue 7",
        state: "open",
        body: "body",
        html_url: "https://github.com/o/r/issues/7",
        parent_issue_url: "https://api.github.com/repos/o/r/issues/1",
      });
    }
    if (url.includes("/issues/7/sub_issues")) {
      return jsonRes(200, [{ number: 8, title: "Sub 8", state: "open", html_url: "https://github.com/o/r/issues/8" }]);
    }
    if (url.includes("/issues/7/dependencies/blocked_by")) {
      return jsonRes(404, { message: "Not enabled" });
    }
    if (url.includes("/issues/7/dependencies/blocking")) {
      return jsonRes(200, [
        { number: 9, title: "Block 9", state: "open", html_url: "https://github.com/o/r/issues/9" },
      ]);
    }
    if (url.includes("/issues/7/comments") && init.method === "GET") {
      return jsonRes(200, [
        {
          id: 50,
          body: "hello",
          user: { login: "bob" },
          created_at: "2026-12-27T01:00:00Z",
          updated_at: "2026-12-27T01:05:00Z",
          html_url: "https://github.com/o/r/issues/7#issuecomment-50",
        },
      ]);
    }
    if (url.includes("/issues/7/comments") && init.method === "POST") {
      return jsonRes(201, { id: 51, html_url: "https://github.com/o/r/issues/7#issuecomment-51" });
    }
    if (url.includes("/pulls/10/comments")) {
      return jsonRes(200, [
        {
          id: 60,
          body: "nit",
          user: { login: "carol" },
          path: "src/a.ts",
          line: 1,
          side: "RIGHT",
          commit_id: headSha,
          in_reply_to_id: null,
          created_at: "2026-12-27T02:00:00Z",
          updated_at: "2026-12-27T02:00:00Z",
          html_url: "https://github.com/o/r/pull/10#discussion_r60",
        },
      ]);
    }
    if (url.includes("/pulls/10/reviews") && init.method === "GET") {
      return jsonRes(200, [
        {
          id: 70,
          state: "APPROVED",
          body: "lgtm",
          user: { login: "dave" },
          commit_id: headSha,
          submitted_at: "2026-12-27T03:00:00Z",
          html_url: "https://github.com/o/r/pull/10#pullrequestreview-70",
        },
      ]);
    }
    if (url.includes("/pulls/10/reviews") && init.method === "POST") {
      return jsonRes(200, {
        id: 71,
        state: "COMMENTED",
        body: "review body",
        user: { login: "app:fleet[bot]" },
        commit_id: headSha,
        submitted_at: "2026-12-27T03:10:00Z",
        html_url: "https://github.com/o/r/pull/10#pullrequestreview-71",
      });
    }
    if (url.endsWith("/pulls/10")) {
      return jsonRes(200, sampleRawPr({ number: 10 }));
    }
    if (url.includes(`/commits/${headSha}/check-runs`)) {
      return jsonRes(200, {
        total_count: 1,
        check_runs: [
          {
            id: 80,
            name: "typecheck",
            status: "completed",
            conclusion: "success",
            head_sha: headSha,
            started_at: "2026-12-27T03:00:00Z",
            completed_at: "2026-12-27T03:01:00Z",
            html_url: "https://github.com/o/r/runs/80",
            output: { title: "OK", summary: "passed" },
          },
        ],
      });
    }
    if (url.includes(`/commits/${headSha}/status`)) {
      return jsonRes(200, { state: "success", statuses: [{ context: "ci", state: "success" }] });
    }
    if (url.includes("/actions/runs/555/artifacts")) {
      return jsonRes(200, {
        artifacts: [
          {
            id: 90,
            name: "build-out",
            size_in_bytes: 1024,
            expired: false,
            archive_download_url: "https://secret-download.example/token=abc",
            workflow_run: { id: 555, head_sha: headSha },
          },
        ],
      });
    }
    if (url.endsWith("/issues") && init.method === "POST") {
      return jsonRes(201, { number: 100, title: "New", body: "b", html_url: "https://github.com/o/r/issues/100" });
    }
    if (url.endsWith("/issues/100") && init.method === "PATCH") {
      return jsonRes(200, {
        number: 100,
        title: "Updated",
        state: "closed",
        body: "b",
        html_url: "https://github.com/o/r/issues/100",
      });
    }
    return jsonRes(404, { message: "not found" });
  });

  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  const commits = await gh.listCommits("o/r");
  assert.equal(commits.items[0]?.sha, headSha);
  assert.equal(commits.meta.identity?.appSlug, "fleet");

  const commit = await gh.getCommit("o/r", headSha);
  assert.equal(commit.data?.stats?.total, 6);

  const file = await gh.getFileContent("o/r", "src/a.ts", { maxBytes: 5 });
  assert.equal(file.data?.content, "hello");
  assert.equal(file.data?.truncated, true);

  await assert.rejects(
    () => gh.getFileContent("o/r", "../secret"),
    (err: unknown) => {
      assert.equal((err as { code?: string }).code, "invalid_path");
      return true;
    },
  );

  const issue = await gh.getIssue("o/r", 7);
  assert.equal(issue.data?.title, "Issue 7");

  const comments = await gh.listIssueCommentsMcp("o/r", 7);
  assert.equal(comments.items[0]?.id, 50);

  const prComments = await gh.listPullRequestComments("o/r", 10);
  assert.equal(prComments.items[0]?.path, "src/a.ts");

  const reviews = await gh.listPullRequestReviews("o/r", 10);
  assert.equal(reviews.items[0]?.state, "APPROVED");

  const checks = await gh.listCheckRuns("o/r", headSha);
  assert.equal(checks.data?.combinedState, "success");
  assert.equal(checks.data?.checkRuns[0]?.name, "typecheck");

  const graph = await gh.getIssueGraph("o/r", 7);
  assert.equal(graph.data?.parent?.number, 1);
  assert.equal(graph.data?.subIssues[0]?.number, 8);
  assert.deepEqual(graph.data?.blockedBy, []);
  assert.equal(graph.data?.blocking[0]?.number, 9);

  const artifacts = await gh.listWorkflowRunArtifacts("o/r", 555);
  assert.equal(artifacts.items[0]?.name, "build-out");
  assert.equal("archive_download_url" in (artifacts.items[0] as object), false);

  const createdIssue = await gh.createIssue("o/r", { title: "New", body: "b" });
  assert.equal(createdIssue.number, 100);
  assert.equal(createdIssue.identity?.appSlug, "fleet");

  const updatedIssue = await gh.updateIssue("o/r", 100, { title: "Updated", state: "closed" });
  assert.equal(updatedIssue.state, "closed");
  assert.equal(updatedIssue.identity?.appSlug, "fleet");

  const posted = await gh.postIssueCommentMcp("o/r", 7, "hi");
  assert.equal(posted.id, 51);
  assert.equal(posted.identity?.appSlug, "fleet");

  await assert.rejects(
    () => gh.createPullRequestReview("o/r", 10, { expectedHeadSha: "f".repeat(40), event: "COMMENT", body: "bad sha" }),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 409);
      assert.equal((err as { code?: string }).code, "head_sha_mismatch");
      return true;
    },
  );
  const review = await gh.createPullRequestReview("o/r", 10, {
    expectedHeadSha: headSha,
    event: "COMMENT",
    body: "review body",
  });
  assert.equal(review.id, 71);
  assert.equal(review.identity?.appSlug, "fleet");
});

test("#32361: getIssueGraph never swallows 403 auth errors on sub-lists", async () => {
  const { fetchFn } = makePoolFetch((_leg, url) => {
    if (url.endsWith("/issues/7")) {
      return jsonRes(200, { number: 7, title: "Issue 7", state: "open", html_url: "https://github.com/o/r/issues/7" });
    }
    return jsonRes(403, { message: "Forbidden" });
  });
  const gh = new AppRotationGitHubWriter(config, fetchFn, () => NOW_MS);
  await assert.rejects(
    () => gh.getIssueGraph("o/r", 7),
    (err: unknown) => {
      assert.equal((err as { status?: number }).status, 403);
      return true;
    },
  );
});

test("#32361: dispatchWorkflow matches real run/jobs or returns honest pending without fabricating IDs", async () => {
  const sha = "a".repeat(40);
  // Case 1: matched run with real job IDs
  const matched = makePoolFetch((_leg, url, init) => {
    if (init.method === "POST") return new Response(null, { status: 204 });
    if (url.includes("/runs?event=workflow_dispatch")) {
      return jsonRes(200, {
        workflow_runs: [
          {
            id: 9001,
            event: "workflow_dispatch",
            head_sha: sha,
            head_branch: "main",
            html_url: "https://github.com/o/r/actions/runs/9001",
            created_at: new Date(NOW_MS).toISOString(),
          },
        ],
      });
    }
    if (url.includes("/actions/runs/9001/jobs")) {
      return jsonRes(200, { jobs: [{ id: 1234 }, { id: 5678 }] });
    }
    return jsonRes(404, {});
  });
  const gh1 = new AppRotationGitHubWriter(config, matched.fetchFn, () => NOW_MS, { sleepFn: async () => {} });
  const r1 = await gh1.dispatchWorkflow("o/r", {
    workflowId: "fleet-hosted-worker-tests.yml",
    ref: "main",
    pollForRunMs: 1000,
    pollIntervalMs: 10,
  });
  assert.equal(r1.matchStatus, "matched");
  assert.equal(r1.runId, 9001);
  assert.equal(r1.runUrl, "https://github.com/o/r/actions/runs/9001");
  assert.deepEqual(r1.jobIds, [1234, 5678]);
  assert.equal(r1.headSha, sha);
  assert.equal(r1.identity?.appSlug, "fleet");

  // Case 2: run has not appeared — honest pending, never fabricated
  let clock = NOW_MS;
  const pending = makePoolFetch(
    (_leg, _url, init) => {
      if (init.method === "POST") return new Response(null, { status: 204 });
      return jsonRes(200, { workflow_runs: [] });
    },
    () => clock,
  );
  const gh2 = new AppRotationGitHubWriter(config, pending.fetchFn, () => clock, {
    sleepFn: async (ms) => {
      clock += ms;
    },
  });
  const r2 = await gh2.dispatchWorkflow("o/r", {
    workflowId: "fleet-hosted-worker-tests.yml",
    ref: "main",
    pollForRunMs: 100,
    pollIntervalMs: 50,
  });
  assert.equal(r2.matchStatus, "pending");
  assert.equal(r2.runId, null);
  assert.equal(r2.runUrl, null);
  assert.deepEqual(r2.jobIds, []);
  assert.equal(r2.headSha, null);
});

test("#32361: FixtureGitHubWriter implements extended GitHubMcpSurface with identity", async () => {
  const fx = new FixtureGitHubWriter();
  const sha = "c".repeat(40);
  fx.seedCommit("o/r", {
    sha,
    message: "init",
    authorName: "Dev",
    authorLogin: "dev",
    authorDate: "2026-12-27T00:00:00Z",
    htmlUrl: null,
    parents: [],
    stats: { additions: 1, deletions: 0, total: 1 },
    files: [{ filename: "README.md", status: "added", additions: 1, deletions: 0, changes: 1 }],
    truncated: false,
  });
  fx.seedFileContent("o/r", {
    path: "README.md",
    ref: "main",
    sha: "d".repeat(40),
    size: 5,
    encoding: "utf-8",
    content: "hello",
    truncated: false,
  });
  const created = await fx.createIssue("o/r", { title: "Fixture issue", body: "desc" });
  assert.equal(created.identity?.actor, "fixture-app[bot]");
  const got = await fx.getIssue("o/r", created.number);
  assert.equal(got.data?.title, "Fixture issue");
  assert.equal(got.meta.identity?.legKey, "fixture");
  const comment = await fx.postIssueCommentMcp("o/r", created.number, "hi");
  assert.ok(comment.id);
  const comments = await fx.listIssueCommentsMcp("o/r", created.number);
  assert.equal(comments.items[0]?.body, "hi");
  assert.equal((await fx.listCommits("o/r")).items.length, 1);
  assert.equal((await fx.getCommit("o/r", sha)).data?.sha, sha);
  assert.equal((await fx.getFileContent("o/r", "README.md", { ref: "main" })).data?.content, "hello");
  const pr = await fx.createPullRequest("o/r", { title: "PR", body: "b", head: "f", base: "main" });
  const rev = await fx.createPullRequestReview("o/r", pr.number, {
    expectedHeadSha: pr.headSha,
    event: "APPROVE",
    body: "ok",
  });
  assert.equal(rev.state, "APPROVED");
  assert.equal((await fx.listPullRequestReviews("o/r", pr.number)).items.length, 1);
  const graph = await fx.getIssueGraph("o/r", created.number);
  assert.equal(graph.data?.number, created.number);
});
