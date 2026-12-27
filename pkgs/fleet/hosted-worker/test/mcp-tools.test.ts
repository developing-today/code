// Tests for F27 typed fleet.* MCP tool endpoints (/v1/mcp/tools, /v1/mcp/tools/call).
// Oracles:
//   - IC-3 contract (PROJECT.md): endpoint auth, scope/capability/repo enforcement,
//     forbidden-tool refusal, untrusted header refusal, service-policy intersection,
//     read-only mirror fallback separation from mutating tools, durable D1 queue
//     enqueue/readback, and durable D1 idempotency/audit replay & conflict semantics.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { openD1QueueStore } from "../src/d1-queue-store.ts";
import { FailClosed } from "../src/errors.ts";
import { FixtureGitHubWriter, PROTECTED_LABELS } from "../src/github.ts";
import { D1McpAuditStore, MemoryMcpAuditStore, openD1McpAuditStore } from "../src/mcp-audit-store.ts";
import { HttpRehostClient, UnavailableRehostClient } from "../src/rehost-client.ts";
import { dispatch } from "../src/router.ts";
import { buildDeps } from "../src/worker.ts";
import { withDb } from "./d1-double.ts";
import { BINDING_A, bearerReq, makeHarness } from "./helpers.ts";

const MCP_SERVICE_TOKEN = "svc-token-for-mcp-tools-0123456789abcdef";
const OTHER_SERVICE_TOKEN = "svc-token-for-other-door-0123456789abcdef";
const ALLOWED_REPO = "developing-today/code";
const FORBIDDEN_REPO = "other-org/secret-repo";

async function makeMcpEnv(
  d1: Parameters<typeof openD1QueueStore>[0],
  opts: { policyJson?: string; allowedRepos?: string } = {},
) {
  const h = await makeHarness();
  const fixture = JSON.stringify({
    subjects: [],
    service_tokens: [
      {
        sha256: await sha256Hex(MCP_SERVICE_TOKEN),
        binding_id: BINDING_A,
        routes: ["mcp-tools"],
        active: true,
        label: "mcpx-broker",
      },
      {
        sha256: await sha256Hex(OTHER_SERVICE_TOKEN),
        binding_id: BINDING_A,
        routes: ["query"],
        active: true,
        label: "query-only",
      },
    ],
  });
  const config = configFromEnv({
    TENANCY_FIXTURE_JSON: fixture,
    ...(opts.allowedRepos !== undefined ? { MCP_ALLOWED_REPOS: opts.allowedRepos } : {}),
    ...(opts.policyJson !== undefined ? { MCP_SERVICE_POLICIES_JSON: opts.policyJson } : {}),
  });
  const gh = new FixtureGitHubWriter();
  gh.seedBranch(ALLOWED_REPO, { name: "main", sha: "a".repeat(40), protected: true });
  gh.seedPullRequest(ALLOWED_REPO, {
    number: 101,
    title: "Disposable test PR",
    body: "body",
    state: "open",
    draft: false,
    merged: false,
    mergedAt: null,
    headRef: "feat/demo",
    headSha: "1".repeat(40),
    baseRef: "main",
    baseSha: "a".repeat(40),
    headRepo: ALLOWED_REPO,
    isFork: false,
    labels: [],
    author: "agent",
    htmlUrl: `https://github.com/${ALLOWED_REPO}/pull/101`,
    updatedAt: "2026-12-26T04:00:00Z",
    mergeable: true,
    mergeableState: "clean",
  });
  gh.seedPullRequestDiff(ALLOWED_REPO, {
    number: 101,
    filesCount: 1,
    additions: 5,
    deletions: 1,
    changes: 6,
    truncated: false,
    files: [{ filename: "README.md", status: "modified", additions: 5, deletions: 1, changes: 6 }],
  });

  const queueStore = openD1QueueStore(d1);
  const auditStore = openD1McpAuditStore(d1);
  const rehostClient = new UnavailableRehostClient("rehost_offline_test");

  const deps: AuthDeps = {
    config,
    jwksFetcher: h.deps.jwksFetcher,
    githubItems: gh,
    githubMcp: gh,
    queueStore,
    mcpAuditStore: auditStore,
    rehostClient,
  };
  return { deps, gh, auditStore, queueStore };
}

function callReq(body: Record<string, unknown>, token = MCP_SERVICE_TOKEN, extraHeaders: Record<string, string> = {}) {
  return bearerReq("/v1/mcp/tools/call", token, {
    method: "POST",
    headers: { "content-type": "application/json", ...extraHeaders },
    body: JSON.stringify(body),
  });
}

const FULL_CALLER = {
  agent_id: "agt_test_1",
  seat: "disposable-seat-01",
  scopes: ["fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"],
  repos: [ALLOWED_REPO],
  capabilities: [
    "fleet.enrollment.status",
    "fleet.repo.branches.list",
    "fleet.repo.pulls.list",
    "fleet.repo.pulls.get",
    "fleet.repo.pulls.diff",
    "fleet.repo.issues.get",
    "fleet.repo.issues.list",
    "fleet.queue.enqueue",
    "fleet.queue.readback",
    "fleet.test.dispatch",
    "fleet.test.status",
    "fleet.test.logs",
    "fleet.pr.create",
    "fleet.pr.update",
    "fleet.pr.comment",
    "fleet.pr.merge",
  ],
};

test(
  "IC-3 oracle: auth refusal (401), route scope refusal (403), and scoped GET /v1/mcp/tools filtering",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);

    // Unauthenticated refused
    const unauth = await dispatch(new Request("https://fleet-hosted.test/v1/mcp/tools"), deps);
    assert.equal(unauth.status, 401);

    // Service token without mcp-tools route scope refused
    const wrongRoute = await dispatch(bearerReq("/v1/mcp/tools", OTHER_SERVICE_TOKEN), deps);
    assert.equal(wrongRoute.status, 403);

    // Read-only caller with explicit non-wildcard capabilities sees only fleet:read tools
    const readRes = await dispatch(
      bearerReq(
        `/v1/mcp/tools?scopes=fleet:read&repos=${encodeURIComponent(ALLOWED_REPO)}&capabilities=fleet.enrollment.status,fleet.repo.branches.list,fleet.repo.pulls.list,fleet.repo.pulls.get,fleet.repo.pulls.diff,fleet.repo.issues.list`,
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    assert.equal(readRes.status, 200);
    // Wildcard capability on unpolicied GET /v1/mcp/tools is rejected 403
    const wildRes = await dispatch(
      bearerReq(
        `/v1/mcp/tools?scopes=fleet:read&repos=${encodeURIComponent(ALLOWED_REPO)}&capabilities=fleet.enrollment.status,fleet.repo.*`,
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    assert.equal(wildRes.status, 403);
    const readBody = (await readRes.json()) as { tools: { name: string }[] };
    const names = readBody.tools.map((t) => t.name);
    assert.ok(names.includes("fleet.enrollment.status"));
    assert.ok(names.includes("fleet.repo.branches.list"));
    assert.equal(names.includes("fleet.pr.merge"), false);
    assert.equal(names.includes("fleet.test.dispatch"), false);
    assert.equal(names.includes("fleet.queue.enqueue"), false);

    // Untrusted widening headers refused
    const headerAttack = await dispatch(
      callReq({ tool: "fleet.enrollment.status", caller: FULL_CALLER }, MCP_SERVICE_TOKEN, {
        "x-fleet-scopes": "fleet:pr:merge",
      }),
      deps,
    );
    assert.equal(headerAttack.status, 403);
    assert.equal(((await headerAttack.json()) as { error: string }).error, "forbidden_capability");
  }),
);

test(
  "IC-3 oracle: service policy & MCP_ALLOWED_REPOS ceilings strictly prevent widening and cross-repo escalation",
  withDb(async (d1) => {
    const policyJson = JSON.stringify({
      "mcpx-broker": {
        scopes: ["fleet:read"],
        repos: [ALLOWED_REPO],
        capabilities: ["fleet.enrollment.status", "fleet.repo.*"],
      },
    });
    const { deps } = await makeMcpEnv(d1, { policyJson, allowedRepos: ALLOWED_REPO });

    // Caller tries to widen to fleet:pr:merge — blocked by server policy!
    const widened = await dispatch(
      callReq({
        tool: "fleet.pr.merge",
        idempotency_key: "k-widen",
        args: { repo: ALLOWED_REPO, number: 101, expected_head_sha: "1".repeat(40) },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(widened.status, 403);
    assert.equal(((await widened.json()) as { error: string }).error, "forbidden_capability");

    // Cross-repo attempt blocked
    const crossRepo = await dispatch(
      callReq({
        tool: "fleet.repo.branches.list",
        args: { repo: FORBIDDEN_REPO },
        caller: { ...FULL_CALLER, repos: [ALLOWED_REPO, FORBIDDEN_REPO] },
      }),
      deps,
    );
    assert.equal(crossRepo.status, 403);
    assert.equal(((await crossRepo.json()) as { error: string }).error, "forbidden_capability");
  }),
);

test(
  "IC-3 oracle: forbidden tools (shell, secret export, label/project writes) always return 403 forbidden_capability",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const forbidden = [
      "shell",
      "fleet.shell",
      "fleet.exec",
      "secrets.export",
      "fleet.secrets.lookup",
      "fleet.token.export",
      "fleet.repo.labels.write",
      "fleet.queue.labels.set",
      "project.write",
    ];
    for (const tool of forbidden) {
      const res = await dispatch(
        callReq({
          tool,
          idempotency_key: `forbid-${tool}`,
          args: { repo: ALLOWED_REPO },
          caller: { ...FULL_CALLER, capabilities: ["*"] },
        }),
        deps,
      );
      assert.equal(res.status, 403, `tool ${tool} must be refused`);
      assert.equal(((await res.json()) as { error: string }).error, "forbidden_capability");
    }
  }),
);

test(
  "issue lookup is a repo-scoped read and distinguishes issues from pull requests",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    const tool = "fleet.repo.issues.get";
    const caller = { ...FULL_CALLER, scopes: ["fleet:read"], capabilities: [tool] };
    const issue = gh.seedItem({
      repo: ALLOWED_REPO,
      kind: "issue",
      number: 91,
      url: `https://github.com/${ALLOWED_REPO}/issues/91`,
      title: "Fixture issue",
      body: "Context from the issue body",
      state: "open",
      labels: ["needs-review"],
    });
    gh.seedItem({ ...issue, kind: "pr", number: 92 });
    const counters = { reads: 0 };
    const guardedDeps = {
      ...deps,
      githubItems: {
        getItem: async (repo: string, kind: "issue" | "pr", number: number) => {
          counters.reads++;
          return gh.getItem(repo, kind, number);
        },
        listItems: (repo: string) => gh.listItems(repo),
      },
    };
    const get = (repo: string, number: number, who = caller) =>
      dispatch(callReq({ tool, args: { repo, number }, caller: who }), guardedDeps);

    const denied = await get("other-org/private", 91);
    assert.equal(denied.status, 403);
    assert.equal((await get(ALLOWED_REPO, 91, { ...caller, scopes: ["fleet:test"] })).status, 403);
    assert.equal((await get(ALLOWED_REPO, Number.MAX_SAFE_INTEGER + 1)).status, 400);
    assert.equal(counters.reads, 0);

    const lookup = await get(ALLOWED_REPO, 91);
    assert.equal(lookup.status, 200);
    const envelope = (await lookup.json()) as { source: string; data: { kind: string; body: string; labels: string[] } };
    assert.equal(envelope.source, "github_live");
    assert.equal(envelope.data.kind, "issue");
    assert.equal(envelope.data.body, issue.body);
    assert.deepEqual(envelope.data.labels, issue.labels);
    for (const number of [92, 93]) {
      const missing = await get(ALLOWED_REPO, number);
      assert.equal(missing.status, 404);
      assert.equal(((await missing.json()) as { error: string }).error, "issue_not_found");
    }
    assert.equal(counters.reads, 3);
  }),
);

test(
  "selects GitHub or the read-only Git mirror for authorized repository reads",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    const mirrorCalls: URL[] = [];
    const pull = {
      number: 101, title: "Replicated issue-free PR", state: "open",
      head_ref: "feat/read", head_sha: "b".repeat(40), base_ref: "main",
      html_url: `https://github.com/${ALLOWED_REPO}/pull/101`,
    };
    const mirrorRehost = new HttpRehostClient("https://git.security.cab", {
      fetchFn: async (url) => {
        const target = new URL(url);
        mirrorCalls.push(target);
        const meta = { ok: true, repo: ALLOWED_REPO, generated_at: "2026-12-26T03:00:00Z", stale: true };
        if (target.pathname.endsWith("/refs")) {
          return Response.json({
            ...meta, generation_id: "test-generation",
            refs: [{ name: "refs/heads/main", oid: "b".repeat(40), kind: "head" }],
            next_cursor: "next-ref-page",
          });
        }
        if (target.pathname.endsWith("/pulls")) {
          return Response.json({ ...meta, source: "pulls_manifest", pulls: [pull], next_cursor: "next-pr-page" });
        }
        return Response.json({ ...meta, pull: { ...pull, number: Number(target.pathname.split("/").at(-1)) } });
      },
    });
    const reader: AuthDeps = { ...deps, rehostClient: mirrorRehost };
    const call = (tool: string, args: Record<string, unknown>, d = reader) =>
      dispatch(callReq({ tool, args: { repo: ALLOWED_REPO, ...args }, caller: FULL_CALLER }), d);
    const branches = "fleet.repo.branches.list";
    const github = await call(branches, { source: "github" });
    assert.equal(github.status, 200);
    assert.equal((await github.json() as { source: string }).source, "github_live");
    assert.equal(mirrorCalls.length, 0);

    const offlineReader: AuthDeps = { ...reader, githubMcp: undefined };
    const m = await call(branches, { source: "mirror", cursor: "ref-position" }, offlineReader);
    assert.equal(m.status, 200);
    const refs = await m.json() as {
      source: string; stale: boolean; read_only_mode: boolean;
      data: { branches: Array<{ protected: boolean | null }>; next_cursor: string };
    };
    assert.equal(refs.source, "rehost_mirror");
    assert.equal(refs.stale, true);
    assert.equal(refs.read_only_mode, true);
    assert.equal(refs.data.branches[0]?.protected, null);
    assert.equal(refs.data.next_cursor, "next-ref-page");
    assert.equal(mirrorCalls[0]?.searchParams.get("cursor"), "ref-position");

    const list = await call("fleet.repo.pulls.list", { source: "mirror", state: "open", cursor: "pull-position" }, offlineReader);
    assert.equal(list.status, 200);
    const listed = await list.json() as { data: { pulls: Array<{ number: number }>; next_cursor: string } };
    assert.equal(listed.data.pulls[0]?.number, 101);
    assert.equal(listed.data.next_cursor, "next-pr-page");
    assert.equal(mirrorCalls[1]?.searchParams.get("cursor"), "pull-position");
    const detail = await call("fleet.repo.pulls.get", { source: "mirror", number: 101 }, offlineReader);
    assert.equal(detail.status, 200);
    assert.equal((await detail.json() as { source: string }).source, "rehost_mirror");

    const before = mirrorCalls.length;
    for (const [args, status] of [
      [{ source: "other" }, 400],
      [{ source: "auto", cursor: "wrong-source" }, 400],
      [{ source: "mirror", page: 2 }, 400],
      [{ source: "mirror", repo: "other/account" }, 403],
    ] as const) assert.equal((await call(branches, args)).status, status);
    const failGh = (status: number) => ({
      ...gh, listBranches: async () => { throw new FailClosed(status, "github_test_refusal", "refused"); },
    }) as unknown as FixtureGitHubWriter;
    assert.equal((await call(branches, { source: "github" }, { ...reader, githubMcp: failGh(429) })).status, 429);
    assert.equal((await call(branches, { source: "auto" }, { ...reader, githubMcp: failGh(403) })).status, 403);
    assert.equal((await call(branches, { source: "auto", page: 2 }, { ...reader, githubMcp: failGh(429) })).status, 429);
    assert.equal((await call("fleet.pr.create", { source: "mirror", title: "do not write" })).status, 400);
    assert.equal(mirrorCalls.length, before);
  }),
);

test(
  "IC-3 oracle: enrollment.status succeeds even when #32234 replica is unreachable; reads fall back to mirror while writes refuse",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);

    // enrollment.status with offline replica
    const statusRes = await dispatch(
      callReq({
        tool: "fleet.enrollment.status",
        args: { repo: ALLOWED_REPO },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(statusRes.status, 200);
    const statusBody = (await statusRes.json()) as {
      ok: boolean;
      source: string;
      read_only_mode: boolean;
      data: { replica_freshness: { available: boolean; stale: boolean; read_only: boolean } };
    };
    assert.equal(statusBody.ok, true);
    assert.equal(statusBody.source, "github_live");
    assert.equal(statusBody.read_only_mode, false);
    assert.equal(statusBody.data.replica_freshness.available, false);
    assert.equal(statusBody.data.replica_freshness.stale, true);
    assert.equal(statusBody.data.replica_freshness.read_only, true);

    // Simulate GitHub rate-limit outage + live mirror for read fallback separation
    const mirrorRehost = new HttpRehostClient("https://git.security.cab", {
      fetchFn: async (url) => {
        if (url.includes("/refs")) {
          return new Response(
            JSON.stringify({
              ok: true,
              repo: ALLOWED_REPO,
              generation_id: "gen-m",
              generated_at: "2026-12-26T03:00:00Z",
              stale: true,
              refs: [{ name: "refs/heads/main", oid: "m".repeat(40), kind: "head" }],
              next_cursor: null,
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        return new Response(JSON.stringify({ ok: false }), { status: 503 });
      },
    });
    const outageGh = {
      ...gh,
      listBranches: async () => {
        throw new FailClosed(429, "github_rate_limited", "rate limited");
      },
      createPullRequest: async () => {
        throw new FailClosed(429, "github_rate_limited", "rate limited");
      },
    } as unknown as FixtureGitHubWriter;

    const outageDeps: AuthDeps = { ...deps, githubMcp: outageGh, rehostClient: mirrorRehost };

    // Read degrades cleanly to rehost_mirror
    const fallbackRead = await dispatch(
      callReq({
        tool: "fleet.repo.branches.list",
        args: { repo: ALLOWED_REPO },
        caller: FULL_CALLER,
      }),
      outageDeps,
    );
    assert.equal(fallbackRead.status, 200);
    const fbBody = (await fallbackRead.json()) as {
      source: string;
      stale: boolean;
      read_only_mode: boolean;
      data: { branches: { name: string; sha: string }[] };
    };
    assert.equal(fbBody.source, "rehost_mirror");
    assert.equal(fbBody.stale, true);
    assert.equal(fbBody.read_only_mode, true);
    assert.equal(fbBody.data.branches[0]?.sha, "m".repeat(40));

    // Mutating tool NEVER succeeds in mirror mode
    const refusedWrite = await dispatch(
      callReq({
        tool: "fleet.pr.create",
        idempotency_key: "write-during-outage",
        args: { repo: ALLOWED_REPO, title: "t", body: "b", head: "h", base: "main" },
        caller: FULL_CALLER,
      }),
      outageDeps,
    );
    assert.equal(refusedWrite.status, 429);
  }),
);

test(
  "IC-3 oracle: mutating tools require idempotency_key, replay cached result, reject conflicts (409), and persist durable D1 audit",
  withDb(async (d1) => {
    const { deps, gh, auditStore } = await makeMcpEnv(d1);

    // Missing idempotency_key rejected
    const missingKey = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        args: { repo: ALLOWED_REPO, number: 101, body: "hello" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(missingKey.status, 400);
    assert.equal(((await missingKey.json()) as { error: string }).error, "missing_idempotency_key");

    // First call executes once and writes audit row
    const first = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "comment-key-1",
        args: { repo: ALLOWED_REPO, number: 101, body: "hello" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(first.status, 200);
    const firstBody = (await first.json()) as { ok: boolean; idempotent_replay: boolean; data: { url: string } };
    assert.equal(firstBody.ok, true);
    assert.equal(firstBody.idempotent_replay, false);
    assert.equal(gh.comments.length, 1);

    // Retry with reordered JSON keys replays cached response WITHOUT posting a second comment
    const retry = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "comment-key-1",
        args: { body: "hello", number: 101, repo: ALLOWED_REPO },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(retry.status, 200);
    const retryBody = (await retry.json()) as { idempotent_replay: boolean; data: { url: string } };
    assert.equal(retryBody.idempotent_replay, true);
    assert.equal(retryBody.data.url, firstBody.data.url);
    assert.equal(gh.comments.length, 1, "replay must NOT re-execute mutation");

    // Reusing same key with different args returns 409 idempotency_conflict
    const conflict = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "comment-key-1",
        args: { repo: ALLOWED_REPO, number: 101, body: "DIFFERENT" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(conflict.status, 409);
    assert.equal(((await conflict.json()) as { error: string }).error, "idempotency_conflict");

    // Durable audit row exists in SQLite fleet_mcp_audit table
    const row = await auditStore.get("comment-key-1");
    assert.ok(row);
    assert.equal(row.tool, "fleet.pr.comment");
    assert.equal(row.agentId, "agt_test_1");
    assert.equal(row.seat, "disposable-seat-01");
    assert.equal(row.repo, ALLOWED_REPO);
    assert.equal(row.status, "ok");
    assert.ok(row.resultHash && row.resultHash.length === 64);
  }),
);

test(
  "IC-3 oracle: durable D1 queue enqueue/readback, repo-smuggling refusal, PR merge & protected label refusal, and test dispatch",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);

    // Queue enqueue repo-smuggling refused
    const smuggled = await dispatch(
      callReq({
        tool: "fleet.queue.enqueue",
        idempotency_key: "q-smuggle",
        args: {
          repo: ALLOWED_REPO,
          queue: "repo-health-code-pilot",
          packet: { schema: "repo-task/v1", payload: { repo: FORBIDDEN_REPO } },
        },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(smuggled.status, 403);
    assert.equal(((await smuggled.json()) as { error: string }).error, "forbidden_capability");

    // Valid dry-run enqueue + readback
    const enq = await dispatch(
      callReq({
        tool: "fleet.queue.enqueue",
        idempotency_key: "q-enq-1",
        args: {
          repo: ALLOWED_REPO,
          queue: "repo-health-code-pilot",
          dry_run: true,
          packet: {
            schema: "repo-task/v1",
            kind: "generic",
            title: "Synthetic dry-run",
            dedupe_key: "m5-dry-run",
            payload: { repo: ALLOWED_REPO },
          },
        },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(enq.status, 200);
    const rb = await dispatch(
      callReq({
        tool: "fleet.queue.readback",
        args: { queue: "repo-health-code-pilot" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(rb.status, 200);
    assert.equal(((await rb.json()) as { source: string }).source, "queue_d1");

    // Test dispatch allowlisted passes, non-allowlisted fails 403
    const okDispatch = await dispatch(
      callReq({
        tool: "fleet.test.dispatch",
        idempotency_key: "wf-ok",
        args: { repo: ALLOWED_REPO, workflow_id: "fleet-hosted-worker-tests.yml", ref: "main" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(okDispatch.status, 200);
    const runId = ((await okDispatch.json()) as { data: { runId: number } }).data.runId;
    const statusRes = await dispatch(
      callReq({ tool: "fleet.test.status", args: { repo: ALLOWED_REPO, run_id: runId }, caller: FULL_CALLER }),
      deps,
    );
    assert.equal(statusRes.status, 200);

    const badDispatch = await dispatch(
      callReq({
        tool: "fleet.test.dispatch",
        idempotency_key: "wf-bad",
        args: { repo: ALLOWED_REPO, workflow_id: "evil.yml", ref: "main" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(badDispatch.status, 403);

    // PR merge with protected label refused, clean PR with matching SHA succeeds
    gh.seedPullRequest(ALLOWED_REPO, {
      number: 102,
      title: "Held PR",
      body: "",
      state: "open",
      draft: false,
      merged: false,
      mergedAt: null,
      headRef: "feat/held",
      headSha: "3".repeat(40),
      baseRef: "main",
      baseSha: "a".repeat(40),
      headRepo: ALLOWED_REPO,
      isFork: false,
      labels: [PROTECTED_LABELS[0]],
      author: "human",
      htmlUrl: `https://github.com/${ALLOWED_REPO}/pull/102`,
      updatedAt: "2026-12-26T04:00:00Z",
      mergeable: true,
      mergeableState: "clean",
    });
    const heldRes = await dispatch(
      callReq({
        tool: "fleet.pr.merge",
        idempotency_key: "merge-held",
        args: { repo: ALLOWED_REPO, number: 102, expected_head_sha: "3".repeat(40) },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(heldRes.status, 409);
    assert.equal(((await heldRes.json()) as { error: string }).error, "protected_label");

    const okMerge = await dispatch(
      callReq({
        tool: "fleet.pr.merge",
        idempotency_key: "merge-101",
        args: { repo: ALLOWED_REPO, number: 101, expected_head_sha: "1".repeat(40), merge_method: "squash" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(okMerge.status, 200);
    assert.equal(
      ((await okMerge.json()) as { data: { merged: boolean; readbackConfirmed: boolean } }).data.readbackConfirmed,
      true,
    );

    // buildDeps wiring check: QUEUE_D1 selects D1McpAuditStore, unbound selects MemoryMcpAuditStore
    assert.ok(buildDeps({ QUEUE_D1: d1 }).mcpAuditStore instanceof D1McpAuditStore);
    assert.ok(buildDeps({}).mcpAuditStore instanceof MemoryMcpAuditStore);
  }),
);

test("F23 oracle: buildDeps reuses AppRotationGitHubWriter per fetch+config fingerprint and isolates swaps", async () => {
  const keyPair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const pkcs8Bytes = new Uint8Array(await crypto.subtle.exportKey("pkcs8", keyPair.privateKey));
  const pkcs8B64url = Buffer.from(pkcs8Bytes)
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");

  const envA = {
    GITHUB_APP_ID: "123456",
    GITHUB_APP_PRIVATE_KEY_PKCS8: pkcs8B64url,
    GITHUB_APP_INSTALLATION_IDS: "111,222",
  };
  const envB = { ...envA, GITHUB_APP_INSTALLATION_IDS: "222,111" };

  const origFetch = globalThis.fetch;
  try {
    const fetch1: typeof globalThis.fetch = async () => new Response("{}", { status: 200 });
    const fetch2: typeof globalThis.fetch = async () => new Response("{}", { status: 200 });

    globalThis.fetch = fetch1;
    const d1 = buildDeps(envA);
    const d2 = buildDeps(envA);
    const dDiffOrder = buildDeps(envB);
    assert.strictEqual(d1.githubWriter, d2.githubWriter, "same fetch + config must reuse writer instance");
    assert.notStrictEqual(d1.githubWriter, dDiffOrder.githubWriter, "changed installation order must not share cache");

    globalThis.fetch = fetch2;
    const dSwapped = buildDeps(envA);
    assert.notStrictEqual(d1.githubWriter, dSwapped.githubWriter, "swapped globalThis.fetch must isolate writer cache");
  } finally {
    globalThis.fetch = origFetch;
  }
});

test(
  "regression(Reviewer 2 #2 & #3, Challenger 2 #1 & #11): queue.enqueue blocks implementation_repo/nested smuggling and queue.readback isolates show and list by caller.repos",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);

    // 1. implementation_repo smuggling on fleet.queue.enqueue
    const implSmuggle = await dispatch(
      callReq({
        tool: "fleet.queue.enqueue",
        idempotency_key: "q-impl-smuggle",
        args: {
          repo: ALLOWED_REPO,
          queue: "repo-health-code-pilot",
          packet: {
            schema: "repo-task/v1",
            kind: "cross-repo-change",
            payload: { repo: ALLOWED_REPO, implementation_repo: FORBIDDEN_REPO },
          },
        },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(implSmuggle.status, 403);
    assert.equal(((await implSmuggle.json()) as { error: string }).error, "forbidden_capability");

    // 2. nested packet.payload.packet.repo smuggling on fleet.queue.enqueue
    const nestedSmuggle = await dispatch(
      callReq({
        tool: "fleet.queue.enqueue",
        idempotency_key: "q-nested-smuggle",
        args: {
          repo: ALLOWED_REPO,
          queue: "repo-health-code-pilot",
          packet: {
            schema: "repo-task/v1",
            payload: {
              packet: { repo: FORBIDDEN_REPO },
            },
          },
        },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(nestedSmuggle.status, 403);
    assert.equal(((await nestedSmuggle.json()) as { error: string }).error, "forbidden_capability");

    // 3. Seed allowed, forbidden, cross-repo (implementation_repo outside caller.repos), and repo-less tasks directly
    const baseTask = {
      queue: "repo-health-code-pilot",
      manual_only: false,
      body: null,
      metadata: {},
      priority: 1,
      status: "queued",
      not_before: null,
      worker_id: null,
      claimed_at: null,
      lease_until: null,
      lane_id: null,
      platform: null,
      attempts: 0,
      max_attempts: 3,
      claim_provider: null,
      claim_model: null,
      claim_variant: null,
      claim_session_id: null,
      resume_session_id: null,
      progress: {},
      result: {},
      last_error: null,
      park_kind: null,
      wait_kind: null,
      ready_condition: null,
      required_budget_minutes: null,
      last_checked_at: null,
      check_outcome: null,
      created_at: "2026-12-26T04:00:00Z",
      updated_at: "2026-12-26T04:00:00Z",
      completed_at: null,
      blocked_deps: [],
      dep_next_recheck_at: null,
      dep_blocked_until: null,
      dep_recheck_seconds: null,
      resolution: null,
      resolution_category: null,
      resolution_substatus: null,
      resolution_reason: null,
      resolution_ref: null,
      resolved_by: null,
      resolved_at: null,
    };

    const allowedRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Allowed task",
      dedupe_key: "m5-readback-allowed",
      payload: { schema: "repo-task/v1", kind: "generic", repo: ALLOWED_REPO },
    });
    const otherRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Secret repo task",
      dedupe_key: "m5-readback-other",
      payload: { schema: "repo-task/v1", kind: "generic", repo: FORBIDDEN_REPO },
    });
    const crossRepoRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Cross-repo task",
      dedupe_key: "m5-readback-cross",
      payload: {
        schema: "repo-task/v1",
        kind: "cross-repo-change",
        repo: ALLOWED_REPO,
        implementation_repo: FORBIDDEN_REPO,
      },
    });
    const repolessRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Repo-less task",
      dedupe_key: "m5-readback-none",
      payload: { schema: "repo-task/v1", kind: "generic" },
    });

    // 4. show for forbidden, cross-repo, and repo-less tasks must all return 403 forbidden_capability
    for (const deniedId of [otherRow.id, crossRepoRow.id, repolessRow.id]) {
      const showDenied = await dispatch(
        callReq({
          tool: "fleet.queue.readback",
          args: { task_id: deniedId },
          caller: { ...FULL_CALLER, repos: [ALLOWED_REPO] },
        }),
        deps,
      );
      assert.equal(showDenied.status, 403, `task ${deniedId} must be refused`);
      assert.equal(((await showDenied.json()) as { error: string }).error, "forbidden_capability");
    }

    // 5. show for allowed-repo task succeeds
    const showAllowed = await dispatch(
      callReq({
        tool: "fleet.queue.readback",
        args: { task_id: allowedRow.id },
        caller: { ...FULL_CALLER, repos: [ALLOWED_REPO] },
      }),
      deps,
    );
    assert.equal(showAllowed.status, 200);

    // 6. list must return ONLY allowed-repo tasks (never leak other repos, cross-repo, or repo-less tasks/counts)
    const listRes = await dispatch(
      callReq({
        tool: "fleet.queue.readback",
        args: { queue: "repo-health-code-pilot" },
        caller: { ...FULL_CALLER, repos: [ALLOWED_REPO] },
      }),
      deps,
    );
    assert.equal(listRes.status, 200);
    const listBody = (await listRes.json()) as { data: { rows: Array<{ id: number; title: string }>; total: number } };
    assert.equal(listBody.data.rows.length, 1);
    assert.equal(listBody.data.total, 1);
    assert.equal(listBody.data.rows[0]?.id, allowedRow.id);
    assert.equal(
      listBody.data.rows.some((r) => r.id === otherRow.id || r.id === crossRepoRow.id || r.id === repolessRow.id),
      false,
    );
  }),
);

test(
  "regression(Challenger 2 #4 & R2 #1): unpolicied service token rejects any wildcard capability",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    for (const badCap of ["*", " * ", "ns:*", "fleet:*", "fleet.*", "fleet.pr.*"]) {
      const res = await dispatch(
        callReq({
          tool: "fleet.enrollment.status",
          args: {},
          caller: { ...FULL_CALLER, capabilities: [badCap] },
        }),
        deps,
      );
      assert.equal(res.status, 403, `expected 403 for capability ${JSON.stringify(badCap)}`);
      assert.equal(((await res.json()) as { error: string }).error, "forbidden_capability");
    }
  }),
);

test(
  "regression(Challenger 2 R2 #3 & #4): array-nested packet smuggling blocked on enqueue/readback and list truncated never leaks forbidden rows",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const arrayCases: Array<[string, Record<string, unknown>]> = [
      ["array payload", { schema: "repo-task/v1", payload: [{ repo: FORBIDDEN_REPO }] }],
      ["array payload.items", { schema: "repo-task/v1", payload: { items: [{ repo: FORBIDDEN_REPO }] } }],
      ["array implementation_repo", { schema: "repo-task/v1", payload: [{ implementation_repo: FORBIDDEN_REPO }] }],
      ["arbitrary nested key", { schema: "repo-task/v1", payload: { meta: { extra: { repo: FORBIDDEN_REPO } } } }],
    ];
    for (const [label, packet] of arrayCases) {
      const res = await dispatch(
        callReq({
          tool: "fleet.queue.enqueue",
          idempotency_key: `q-arr-${label.replace(/\W+/g, "-")}`,
          args: { repo: ALLOWED_REPO, queue: "repo-health-code-pilot", packet },
          caller: FULL_CALLER,
        }),
        deps,
      );
      assert.equal(res.status, 403, label);
      assert.equal(((await res.json()) as { error: string }).error, "forbidden_capability", label);
    }

    const baseTask = {
      queue: "trunc-oracle-q",
      manual_only: false,
      body: null,
      metadata: {},
      priority: 1,
      status: "queued",
      not_before: null,
      worker_id: null,
      claimed_at: null,
      lease_until: null,
      lane_id: null,
      platform: null,
      attempts: 0,
      max_attempts: 3,
      claim_provider: null,
      claim_model: null,
      claim_variant: null,
      claim_session_id: null,
      resume_session_id: null,
      progress: {},
      result: {},
      last_error: null,
      park_kind: null,
      wait_kind: null,
      ready_condition: null,
      required_budget_minutes: null,
      last_checked_at: null,
      check_outcome: null,
      created_at: "2026-12-26T04:00:00Z",
      updated_at: "2026-12-26T04:00:00Z",
      completed_at: null,
      blocked_deps: [],
      dep_next_recheck_at: null,
      dep_blocked_until: null,
      dep_recheck_seconds: null,
      resolution: null,
      resolution_category: null,
      resolution_substatus: null,
      resolution_reason: null,
      resolution_ref: null,
      resolved_by: null,
      resolved_at: null,
    };

    const allowedRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Allowed task",
      dedupe_key: "m5-trunc-allowed",
      payload: { schema: "repo-task/v1", kind: "generic", repo: ALLOWED_REPO },
    });
    const arraySmuggleRow = await deps.queueStore!.insertTask({
      ...baseTask,
      title: "Array smuggle task",
      dedupe_key: "m5-trunc-array-smuggle",
      payload: { schema: "repo-task/v1", kind: "generic", repo: ALLOWED_REPO, items: [{ repo: FORBIDDEN_REPO }] },
    });
    for (let i = 0; i < 25; i++) {
      await deps.queueStore!.insertTask({
        ...baseTask,
        title: `Forbidden task ${i}`,
        dedupe_key: `m5-trunc-forbidden-${i}`,
        payload: { schema: "repo-task/v1", kind: "generic", repo: FORBIDDEN_REPO },
      });
    }

    const listRes = await dispatch(
      callReq({
        tool: "fleet.queue.readback",
        args: { queue: "trunc-oracle-q" },
        caller: { ...FULL_CALLER, repos: [ALLOWED_REPO] },
      }),
      deps,
    );
    assert.equal(listRes.status, 200);
    const listBody = (await listRes.json()) as {
      data: { rows: Array<{ id: number }>; total: number; truncated: boolean };
    };
    assert.equal(listBody.data.rows.length, 1);
    assert.equal(listBody.data.rows[0]?.id, allowedRow.id);
    assert.equal(
      listBody.data.rows.some((r) => r.id === arraySmuggleRow.id),
      false,
    );
    assert.equal(listBody.data.total, 1);
    assert.equal(listBody.data.truncated, false);
  }),
);

test(
  "regression(Reviewer 2 #4): transient 503 error releases idempotency claim so retry succeeds, while deterministic 403 stays cached",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    const origPost = gh.postPullRequestComment.bind(gh);
    let calls = 0;
    gh.postPullRequestComment = async (...args: Parameters<typeof origPost>) => {
      calls += 1;
      if (calls === 1) {
        throw new FailClosed(503, "github_unavailable", "temporary outage");
      }
      return origPost(...args);
    };

    gh.items.push({
      repo: ALLOWED_REPO,
      kind: "pr",
      number: 77,
      title: "Retry PR",
      body: "",
      labels: [],
      url: "https://github.com/developing-today/code/pull/77",
      headSha: "1".repeat(40),
      baseRef: "main",
      draft: false,
      mergeable: true,
    } as never);

    // 1. First call throws transient 503 -> claim must be released
    const first = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "transient-retry-key",
        args: { repo: ALLOWED_REPO, number: 77, body: "hello after retry" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(first.status, 503);
    assert.equal(await deps.mcpAuditStore!.get("transient-retry-key"), null);

    // 2. Retry with same idempotency_key succeeds!
    const retry = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "transient-retry-key",
        args: { repo: ALLOWED_REPO, number: 77, body: "hello after retry" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(retry.status, 200);
    assert.equal(calls, 2);

    // 3. Deterministic 403 error remains cached under idempotency_key
    gh.postPullRequestComment = async () => {
      throw new FailClosed(403, "github_forbidden", "hard refusal");
    };
    const det1 = await dispatch(
      callReq({
        tool: "fleet.pr.comment",
        idempotency_key: "deterministic-403-key",
        args: { repo: ALLOWED_REPO, number: 77, body: "hard fail" },
        caller: FULL_CALLER,
      }),
      deps,
    );
    assert.equal(det1.status, 403);
    const cached = await deps.mcpAuditStore!.get("deterministic-403-key");
    assert.equal(cached?.status, "error");
    assert.equal(cached?.httpStatus, 403);
  }),
);
