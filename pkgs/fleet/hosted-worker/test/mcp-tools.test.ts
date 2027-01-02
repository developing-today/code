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
import { FixtureSecretsStore, MAX_SECRET_VALUE_BYTES } from "../src/secrets-door.ts";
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
    const envelope = (await lookup.json()) as {
      source: string;
      data: { kind: string; body: string; labels: string[] };
    };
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
      number: 101,
      title: "Replicated issue-free PR",
      state: "open",
      head_ref: "feat/read",
      head_sha: "b".repeat(40),
      base_ref: "main",
      html_url: `https://github.com/${ALLOWED_REPO}/pull/101`,
    };
    const mirrorRehost = new HttpRehostClient("https://git.security.cab", {
      fetchFn: async (url) => {
        const target = new URL(url);
        mirrorCalls.push(target);
        const meta = { ok: true, repo: ALLOWED_REPO, generated_at: "2026-12-26T03:00:00Z", stale: true };
        if (target.pathname.endsWith("/refs")) {
          return Response.json({
            ...meta,
            generation_id: "test-generation",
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
    assert.equal(((await github.json()) as { source: string }).source, "github_live");
    assert.equal(mirrorCalls.length, 0);

    const offlineReader: AuthDeps = { ...reader, githubMcp: undefined };
    const m = await call(branches, { source: "mirror", cursor: "ref-position" }, offlineReader);
    assert.equal(m.status, 200);
    const refs = (await m.json()) as {
      source: string;
      stale: boolean;
      read_only_mode: boolean;
      data: { branches: Array<{ protected: boolean | null }>; next_cursor: string };
    };
    assert.equal(refs.source, "rehost_mirror");
    assert.equal(refs.stale, true);
    assert.equal(refs.read_only_mode, true);
    assert.equal(refs.data.branches[0]?.protected, null);
    assert.equal(refs.data.next_cursor, "next-ref-page");
    assert.equal(mirrorCalls[0]?.searchParams.get("cursor"), "ref-position");

    const list = await call(
      "fleet.repo.pulls.list",
      { source: "mirror", state: "open", cursor: "pull-position" },
      offlineReader,
    );
    assert.equal(list.status, 200);
    const listed = (await list.json()) as { data: { pulls: Array<{ number: number }>; next_cursor: string } };
    assert.equal(listed.data.pulls[0]?.number, 101);
    assert.equal(listed.data.next_cursor, "next-pr-page");
    assert.equal(mirrorCalls[1]?.searchParams.get("cursor"), "pull-position");
    const detail = await call("fleet.repo.pulls.get", { source: "mirror", number: 101 }, offlineReader);
    assert.equal(detail.status, 200);
    assert.equal(((await detail.json()) as { source: string }).source, "rehost_mirror");

    const before = mirrorCalls.length;
    for (const [args, status] of [
      [{ source: "other" }, 400],
      [{ source: "auto", cursor: "wrong-source" }, 400],
      [{ source: "mirror", page: 2 }, 400],
      [{ source: "mirror", repo: "other/account" }, 403],
    ] as const)
      assert.equal((await call(branches, args)).status, status);
    const failGh = (status: number) =>
      ({
        ...gh,
        listBranches: async () => {
          throw new FailClosed(status, "github_test_refusal", "refused");
        },
      }) as unknown as FixtureGitHubWriter;
    assert.equal((await call(branches, { source: "github" }, { ...reader, githubMcp: failGh(429) })).status, 429);
    assert.equal((await call(branches, { source: "auto" }, { ...reader, githubMcp: failGh(403) })).status, 403);
    assert.equal(
      (await call(branches, { source: "auto", page: 2 }, { ...reader, githubMcp: failGh(429) })).status,
      429,
    );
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
  "fleet.queue.verb task id repo scope: regression(Reviewer 2 #2 & #3, Challenger 2 #1 & #11) covers queue.enqueue, show/list, and verb repo checks",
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

    // 4. both task-id read surfaces refuse forbidden, cross-repo, and repo-less tasks.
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

      const queueShowDenied = await dispatch(
        callReq({
          tool: "fleet.queue.show",
          args: { task_id: deniedId },
          caller: {
            ...FULL_CALLER,
            capabilities: [...FULL_CALLER.capabilities, "fleet.queue.show"],
            repos: [ALLOWED_REPO],
          },
        }),
        deps,
      );
      assert.equal(queueShowDenied.status, 403, `fleet.queue.show task ${deniedId} must be refused`);
      assert.equal(((await queueShowDenied.json()) as { error: string }).error, "forbidden_capability");

      const queueVerbDenied = await dispatch(
        callReq({
          tool: "fleet.queue.verb",
          idempotency_key: `q-verb-note-denied-${deniedId}`,
          args: { verb: "note-add", payload: { task_id: deniedId, body: "must not be written" } },
          caller: {
            ...FULL_CALLER,
            capabilities: [...FULL_CALLER.capabilities, "fleet.queue.verb"],
            repos: [ALLOWED_REPO],
          },
        }),
        deps,
      );
      assert.equal(queueVerbDenied.status, 403, `fleet.queue.verb must refuse task ${deniedId}`);
      assert.equal(((await queueVerbDenied.json()) as { error: string }).error, "forbidden_capability");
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

    const queueShowAllowed = await dispatch(
      callReq({
        tool: "fleet.queue.show",
        args: { task_id: allowedRow.id },
        caller: {
          ...FULL_CALLER,
          capabilities: [...FULL_CALLER.capabilities, "fleet.queue.show"],
          repos: [ALLOWED_REPO],
        },
      }),
      deps,
    );
    assert.equal(queueShowAllowed.status, 200);

    const queueVerbAllowed = await dispatch(
      callReq({
        tool: "fleet.queue.verb",
        idempotency_key: "q-verb-note-allowed",
        args: { verb: "note-add", payload: { task_id: allowedRow.id, body: "allowed note" } },
        caller: {
          ...FULL_CALLER,
          capabilities: [...FULL_CALLER.capabilities, "fleet.queue.verb"],
          repos: [ALLOWED_REPO],
        },
      }),
      deps,
    );
    assert.equal(queueVerbAllowed.status, 200);

    // 6. readback list returns ONLY allowed-repo tasks (never leak other repos, cross-repo, or repo-less tasks/counts)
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

    // 7. fleet.queue.list must enforce the same visible-row boundary and visible-only counts.
    const fleetListRes = await dispatch(
      callReq({
        tool: "fleet.queue.list",
        args: { queue: "repo-health-code-pilot", limit: 20, rich: true },
        caller: {
          ...FULL_CALLER,
          capabilities: [...FULL_CALLER.capabilities, "fleet.queue.list"],
          repos: [ALLOWED_REPO],
        },
      }),
      deps,
    );
    assert.equal(fleetListRes.status, 200);
    const fleetListBody = (await fleetListRes.json()) as {
      data: { rows: Array<{ id: number }>; total: number; truncated: boolean };
    };
    assert.deepEqual(
      fleetListBody.data.rows.map((r) => r.id),
      [allowedRow.id],
    );
    assert.equal(fleetListBody.data.total, 1);
    assert.equal(fleetListBody.data.truncated, false);

    const store = deps.queueStore!;
    const originalListTasksPage = store.listTasksPage.bind(store);
    const requestedOffsets: number[] = [];
    store.listTasksPage = async (filter) => {
      if (filter.queue === "repo-health-code-pilot" && filter.order === "list") {
        requestedOffsets.push(filter.offset);
        return filter.offset === 0
          ? { rows: Array.from({ length: 500 }, () => otherRow), total: 501 }
          : { rows: [allowedRow], total: 501 };
      }
      return originalListTasksPage(filter);
    };
    try {
      const lateAllowedRes = await dispatch(
        callReq({
          tool: "fleet.queue.list",
          args: { queue: "repo-health-code-pilot", limit: 20, rich: true },
          caller: {
            ...FULL_CALLER,
            capabilities: [...FULL_CALLER.capabilities, "fleet.queue.list"],
            repos: [ALLOWED_REPO],
          },
        }),
        deps,
      );
      assert.equal(lateAllowedRes.status, 200);
      const lateAllowedBody = (await lateAllowedRes.json()) as {
        data: { rows: Array<{ id: number }>; total: number; truncated: boolean };
      };
      assert.deepEqual(
        lateAllowedBody.data.rows.map((r) => r.id),
        [allowedRow.id],
      );
      assert.equal(lateAllowedBody.data.total, 1);
      assert.equal(lateAllowedBody.data.truncated, false);
      assert.deepEqual(requestedOffsets, [0, 500]);
    } finally {
      store.listTasksPage = originalListTasksPage;
    }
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

const M3B_FULL_CALLER = {
  agent_id: "agt_m3b_1",
  seat: "m3b-seat-01",
  scopes: ["fleet:read", "fleet:queue", "fleet:test", "fleet:issue:write", "fleet:pr:write", "fleet:pr:merge"],
  repos: [ALLOWED_REPO],
  capabilities: [
    "fleet.enrollment.status",
    "fleet.repo.branches.list",
    "fleet.repo.commits.list",
    "fleet.repo.commits.get",
    "fleet.repo.file.get",
    "fleet.repo.pulls.list",
    "fleet.repo.pulls.get",
    "fleet.repo.pulls.diff",
    "fleet.repo.pulls.comments.list",
    "fleet.repo.pulls.reviews.list",
    "fleet.repo.checks.list",
    "fleet.repo.issues.list",
    "fleet.repo.issues.get",
    "fleet.repo.issues.comments.list",
    "fleet.repo.issues.graph",
    "fleet.queue.enqueue",
    "fleet.queue.claim",
    "fleet.queue.status",
    "fleet.queue.readback",
    "fleet.test.dispatch",
    "fleet.test.status",
    "fleet.test.logs",
    "fleet.test.artifacts.list",
    "fleet.issue.create",
    "fleet.issue.update",
    "fleet.issue.comment",
    "fleet.pr.create",
    "fleet.pr.update",
    "fleet.pr.comment",
    "fleet.pr.review",
    "fleet.pr.merge",
  ],
};

test(
  "M3b #32361 oracle: trustworthy envelope fields on live, mirror, and queue calls + new read/artifact/mutation tools",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    const mirrorClient = new HttpRehostClient("https://git.security.cab", {
      fetchFn: async (url) => {
        if (url.includes("/comments")) {
          return new Response(
            JSON.stringify({
              ok: true,
              repo: ALLOWED_REPO,
              number: 101,
              kind: "review",
              completeness: "complete",
              stale: false,
              source: "pulls_meta_manifest",
              generated_at: new Date().toISOString(),
              comments: [
                {
                  id: 501,
                  kind: "review",
                  body: "mirrored review comment",
                  author: "reviewer",
                  html_url: "https://example.test/c/501",
                  created_at: new Date().toISOString(),
                  updated_at: new Date().toISOString(),
                  edited: false,
                  path: "src/a.ts",
                  line: 10,
                },
              ],
              next_cursor: "c-next",
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (url.includes("/reviews")) {
          return new Response(
            JSON.stringify({
              ok: true,
              repo: ALLOWED_REPO,
              number: 101,
              completeness: "complete",
              stale: false,
              source: "pulls_meta_manifest",
              generated_at: new Date().toISOString(),
              reviews: [
                {
                  id: 601,
                  state: "APPROVED",
                  body: "mirrored approval",
                  author: "reviewer",
                  commit_id: "1".repeat(40),
                  html_url: "https://example.test/r/601",
                  submitted_at: new Date().toISOString(),
                  dismissed_at: null,
                  edited: false,
                },
              ],
              next_cursor: null,
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        return new Response("not found", { status: 404 });
      },
    });
    deps.rehostClient = mirrorClient;

    const call = async (
      tool: string,
      args: Record<string, unknown>,
      idempotency_key?: string,
      caller = M3B_FULL_CALLER,
    ) => dispatch(callReq({ tool, args, caller, ...(idempotency_key ? { idempotency_key } : {}) }), deps);

    // 1. Issue create + comment + update (with expected_state guard)
    const createdIssueRes = await call(
      "fleet.issue.create",
      { repo: ALLOWED_REPO, title: "M3b test issue", body: "hello", labels: ["test"] },
      "m3b-issue-create-1",
    );
    assert.equal(createdIssueRes.status, 200);
    const createdIssueEnv = (await createdIssueRes.json()) as {
      ok: boolean;
      result: string;
      identity: { kind: string; actor: string };
      permission: { required_scope: string; repo_authorized: boolean; read_only_mode: boolean };
      freshness: { source: string; stale: boolean };
      data: { number: number; state: string };
    };
    assert.equal(createdIssueEnv.ok, true);
    assert.equal(createdIssueEnv.result, "ok");
    assert.equal(createdIssueEnv.permission.required_scope, "fleet:issue:write");
    assert.equal(createdIssueEnv.permission.repo_authorized, true);
    assert.equal(createdIssueEnv.freshness.source, "github_live");
    assert.equal(createdIssueEnv.identity.kind, "github_app");
    const issueNum = createdIssueEnv.data.number;

    // Issue write refused when caller only has fleet:pr:write
    const prWriteOnly = { ...M3B_FULL_CALLER, scopes: ["fleet:read", "fleet:pr:write"] };
    const deniedIssueWrite = await call(
      "fleet.issue.comment",
      { repo: ALLOWED_REPO, number: issueNum, body: "nope" },
      "m3b-issue-comment-denied",
      prWriteOnly,
    );
    assert.equal(deniedIssueWrite.status, 403);

    const commentRes = await call(
      "fleet.issue.comment",
      { repo: ALLOWED_REPO, number: issueNum, body: "first comment" },
      "m3b-issue-comment-1",
    );
    assert.equal(commentRes.status, 200);

    // expected_state mismatch -> 409
    const badUpdate = await call(
      "fleet.issue.update",
      { repo: ALLOWED_REPO, number: issueNum, title: "x", expected_state: "closed" },
      "m3b-issue-update-conflict",
    );
    assert.equal(badUpdate.status, 409);

    const okUpdate = await call(
      "fleet.issue.update",
      { repo: ALLOWED_REPO, number: issueNum, state: "closed", state_reason: "completed", expected_state: "open" },
      "m3b-issue-update-ok",
    );
    assert.equal(okUpdate.status, 200);

    // 2. New read tools: commits.list, commits.get, file.get, issues.comments.list (listIssueCommentsMcp), checks.list, issues.graph, test.artifacts.list
    const commitsList = await call("fleet.repo.commits.list", { repo: ALLOWED_REPO });
    assert.equal(commitsList.status, 200);
    const commitGet = await call("fleet.repo.commits.get", { repo: ALLOWED_REPO, ref: "a".repeat(40) });
    assert.ok(commitGet.status === 200 || commitGet.status === 404);
    const fileGet = await call("fleet.repo.file.get", { repo: ALLOWED_REPO, path: "README.md" });
    assert.ok(fileGet.status === 200 || fileGet.status === 404);
    const issueComments = await call("fleet.repo.issues.comments.list", { repo: ALLOWED_REPO, number: issueNum });
    assert.equal(issueComments.status, 200);
    const issueCommentsBody = (await issueComments.json()) as { data: { comments: { body: string }[] } };
    assert.equal(issueCommentsBody.data.comments.length, 1);
    assert.equal(issueCommentsBody.data.comments[0]?.body, "first comment");

    gh.seedChecks(ALLOWED_REPO, {
      ref: "1".repeat(40),
      combinedState: "success",
      totalCount: 1,
      checkRuns: [
        {
          id: 7001,
          name: "ci/hosted-worker",
          status: "completed",
          conclusion: "success",
          headSha: "1".repeat(40),
          startedAt: "2026-12-26T04:00:00Z",
          completedAt: "2026-12-26T04:01:00Z",
          htmlUrl: "https://github.com/developing-today/code/runs/7001",
          outputTitle: "pass",
          outputSummary: "all green",
        },
      ],
      statuses: [],
    });
    const checksList = await call("fleet.repo.checks.list", { repo: ALLOWED_REPO, ref: "1".repeat(40) });
    assert.equal(checksList.status, 200);
    const graphRes = await call("fleet.repo.issues.graph", { repo: ALLOWED_REPO, number: issueNum });
    assert.equal(graphRes.status, 200);
    const artifactsRes = await call("fleet.test.artifacts.list", { repo: ALLOWED_REPO, run_id: 1 });
    assert.equal(artifactsRes.status, 200);

    // 3. Mirrored PR comments/reviews + trustworthy mirror envelope
    const mComments = await call("fleet.repo.pulls.comments.list", {
      repo: ALLOWED_REPO,
      number: 101,
      source: "mirror",
    });
    assert.equal(mComments.status, 200);
    const mCommentsBody = (await mComments.json()) as {
      source: string;
      result: string;
      identity: { kind: string; actor: string };
      permission: { read_only_mode: boolean };
      data: { comments: { body: string }[]; next_cursor: string | null };
    };
    assert.equal(mCommentsBody.source, "rehost_mirror");
    assert.equal(mCommentsBody.result, "degraded");
    assert.equal(mCommentsBody.identity.kind, "mirror");
    assert.equal(mCommentsBody.permission.read_only_mode, true);
    assert.equal(mCommentsBody.data.comments[0]?.body, "mirrored review comment");
    assert.equal(mCommentsBody.data.next_cursor, "c-next");

    const mReviews = await call("fleet.repo.pulls.reviews.list", {
      repo: ALLOWED_REPO,
      number: 101,
      source: "mirror",
    });
    assert.equal(mReviews.status, 200);
    const mReviewsBody = (await mReviews.json()) as { data: { reviews: { state: string }[] } };
    assert.equal(mReviewsBody.data.reviews[0]?.state, "APPROVED");

    // 4. Auth errors (401/403) NEVER fall back to mirror or swallow into empty lists
    const origComments = gh.listPullRequestComments.bind(gh);
    gh.listPullRequestComments = async () => {
      throw new FailClosed(403, "github_forbidden", "denied");
    };
    const authDenied = await call("fleet.repo.pulls.comments.list", {
      repo: ALLOWED_REPO,
      number: 101,
      source: "auto",
    });
    assert.equal(authDenied.status, 403);
    gh.listPullRequestComments = origComments;

    // 5. PR review requires expected_head_sha and refuses mismatch (409)
    const badReview = await call(
      "fleet.pr.review",
      { repo: ALLOWED_REPO, number: 101, expected_head_sha: "f".repeat(40), event: "APPROVE", body: "stale" },
      "m3b-pr-review-mismatch",
    );
    assert.equal(badReview.status, 409);

    const okReview = await call(
      "fleet.pr.review",
      { repo: ALLOWED_REPO, number: 101, expected_head_sha: "1".repeat(40), event: "COMMENT", body: "looks clean" },
      "m3b-pr-review-ok",
    );
    assert.equal(okReview.status, 200);

    // 6. Stale replica write refusal
    const staleWrite = await call(
      "fleet.pr.merge",
      { repo: ALLOWED_REPO, number: 101, expected_head_sha: "1".repeat(40), replica_stale: true },
      "m3b-stale-write",
    );
    assert.equal(staleWrite.status, 409);
    assert.equal(((await staleWrite.json()) as { error: string }).error, "stale_replica_write_refused");
  }),
);

test(
  "M3b #32361/#32358 oracle: fleet.queue.claim returns broker receipt + enforces repo scope & idempotency; fleet.queue.status works",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const call = async (tool: string, args: Record<string, unknown>, idempotency_key?: string) =>
      dispatch(callReq({ tool, args, caller: M3B_FULL_CALLER, ...(idempotency_key ? { idempotency_key } : {}) }), deps);

    // Enqueue one authorized task
    const enq = await call(
      "fleet.queue.enqueue",
      {
        repo: ALLOWED_REPO,
        queue: "repo-health-code-pilot",
        packet: {
          title: "Claimable M3b task",
          priority: 10,
          dedupe_key: `repo-health:v1:fix:${ALLOWED_REPO}:issue:32361`,
          payload: {
            schema: "repo-task/v1",
            kind: "small_fix",
            repo: ALLOWED_REPO,
            issue: { number: 32361 },
            problem: "Verify fleet.queue.claim broker receipt",
            priority_reason: "M3b acceptance",
            evidence: ["unit test"],
            acceptance: ["claim returns broker receipt and readback"],
            tests: ["test/mcp-tools.test.ts"],
            context_refs: [],
            scope: { include: ["pkgs/fleet/hosted-worker/src/mcp-tools.ts"], exclude: ["unrelated files"] },
            risk: { level: "low", flags: [] },
            timebox_minutes: 20,
            dedupe: { checked_at: new Date().toISOString(), basis: "synthetic test" },
          },
        },
      },
      "m3b-claim-enq-1",
    );
    assert.equal(enq.status, 200);
    const enqBody = (await enq.json()) as { data: { ok: boolean; id?: number; row?: { id: number } } };
    assert.equal(enqBody.data.ok, true, JSON.stringify(enqBody.data));
    const taskId = enqBody.data.id ?? enqBody.data.row?.id;
    assert.ok(typeof taskId === "number" && taskId > 0);

    // Missing idempotency_key on claim -> 400
    const noIdem = await call("fleet.queue.claim", {
      repo: ALLOWED_REPO,
      queue: "repo-health-code-pilot",
      task_id: taskId,
    });
    assert.equal(noIdem.status, 400);

    // Valid claim returns broker receipt + receipt_readback + trustworthy queue_d1 envelope
    const claimRes = await call(
      "fleet.queue.claim",
      { repo: ALLOWED_REPO, queue: "repo-health-code-pilot", task_id: taskId, worker: "agt_m3b_1", lane: "code-1" },
      "m3b-claim-1",
    );
    assert.equal(claimRes.status, 200);
    const claimBody = (await claimRes.json()) as {
      ok: boolean;
      source: string;
      result: string;
      identity: { kind: string; actor: string };
      data: {
        ok: boolean;
        row: { id: number; status: string };
        receipt_readback: { ok: boolean; row: { id: number } };
      };
    };
    assert.equal(claimBody.ok, true);
    assert.equal(claimBody.source, "queue_d1");
    assert.equal(claimBody.result, "ok");
    assert.equal(claimBody.identity.kind, "service");
    assert.equal(claimBody.data.row.id, taskId);
    assert.equal(claimBody.data.row.status, "claimed");
    assert.equal(claimBody.data.receipt_readback.ok, true);
    assert.equal(claimBody.data.receipt_readback.row.id, taskId);

    // Queue status (health and task_id)
    const statusHealth = await call("fleet.queue.status", { queue: "code" });
    assert.equal(statusHealth.status, 200);
    const statusTask = await call("fleet.queue.status", { task_id: taskId });
    assert.equal(statusTask.status, 200);
  }),
);

test(
  "M3b #32361 oracle: TEST_PROFILES dispatch validates profile/inputs and returns honest run_pending or real run/job IDs",
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    const call = async (args: Record<string, unknown>, idempotency_key: string) =>
      dispatch(callReq({ tool: "fleet.test.dispatch", args, caller: M3B_FULL_CALLER, idempotency_key }), deps);

    // Unknown profile -> 400
    assert.equal(
      (await call({ repo: ALLOWED_REPO, profile: "nonexistent-profile", ref: "main" }, "tp-bad-1")).status,
      400,
    );
    // Secret input key -> 400
    assert.equal(
      (
        await call(
          { repo: ALLOWED_REPO, profile: "hosted-worker-tests", ref: "main", inputs: { api_token: "x" } },
          "tp-bad-2",
        )
      ).status,
      400,
    );
    // Disallowed input key for profile -> 400
    assert.equal(
      (
        await call(
          { repo: ALLOWED_REPO, profile: "hosted-worker-tests", ref: "main", inputs: { extra: "x" } },
          "tp-bad-3",
        )
      ).status,
      400,
    );
    // Shell metacharacters in ref -> 400
    assert.equal(
      (await call({ repo: ALLOWED_REPO, profile: "hosted-worker-tests", ref: "main;rm -rf /" }, "tp-bad-4")).status,
      400,
    );
    // Conflicting workflow_id -> 400
    assert.equal(
      (
        await call(
          { repo: ALLOWED_REPO, profile: "hosted-worker-tests", workflow_id: "mcpx-worker-tests.yml", ref: "main" },
          "tp-bad-5",
        )
      ).status,
      400,
    );

    // Valid profile dispatch returning honest matched run/job IDs & head_sha
    gh.dispatchWorkflow = async (repo, input) => ({
      dispatched: true,
      repo,
      workflowId: input.workflowId,
      ref: input.ref,
      runId: 987654,
      runUrl: `https://github.com/${repo}/actions/runs/987654`,
      jobIds: [111, 222],
      headSha: "c".repeat(40),
      matchStatus: "matched",
    });
    const matchedRes = await call(
      { repo: ALLOWED_REPO, profile: "hosted-worker-tests", ref: "main", inputs: { filter: "mcp-tools" } },
      "tp-ok-matched",
    );
    assert.equal(matchedRes.status, 200);
    const matchedBody = (await matchedRes.json()) as {
      freshness: { head_sha: string | null };
      data: {
        profile: string;
        run_id: number | null;
        job_ids: number[];
        head_sha: string | null;
        run_pending: boolean;
      };
    };
    assert.equal(matchedBody.data.profile, "hosted-worker-tests");
    assert.equal(matchedBody.data.run_id, 987654);
    assert.deepEqual(matchedBody.data.job_ids, [111, 222]);
    assert.equal(matchedBody.data.head_sha, "c".repeat(40));
    assert.equal(matchedBody.freshness.head_sha, "c".repeat(40));
    assert.equal(matchedBody.data.run_pending, false);

    // Pending dispatch never fabricates runId
    gh.dispatchWorkflow = async (repo, input) => ({
      dispatched: true,
      repo,
      workflowId: input.workflowId,
      ref: input.ref,
      runId: null,
      runUrl: null,
      jobIds: [],
      headSha: null,
      matchStatus: "pending",
    });
    const pendingRes = await call({ repo: ALLOWED_REPO, profile: "hosted-worker-tests", ref: "main" }, "tp-ok-pending");
    assert.equal(pendingRes.status, 200);
    const pendingBody = (await pendingRes.json()) as {
      data: { run_id: number | null; job_ids: number[]; head_sha: string | null; run_pending: boolean };
    };
    assert.equal(pendingBody.data.run_id, null);
    assert.deepEqual(pendingBody.data.job_ids, []);
    assert.equal(pendingBody.data.head_sha, null);
    assert.equal(pendingBody.data.run_pending, true);
  }),
);

const SECRETS_OIDC_CALLER = {
  agent_id: "agt_m1_secrets",
  seat: "m1-seat-01",
  scopes: ["fleet:secrets:meta", "fleet:secrets:write", "fleet:oidc:admin"],
  repos: [ALLOWED_REPO],
  capabilities: [
    "fleet.secrets.sync",
    "fleet.oidc.grants.list",
    "fleet.oidc.grants.upsert",
    "fleet.oidc.grants.delete",
  ],
};

test(
  "M1 oracle: fleet.secrets.sync rejects oversized value (> MAX_SECRET_VALUE_BYTES) atomically with zero writes to preceding valid entries",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const store = new FixtureSecretsStore();
    deps.secretsStore = store;
    const call = (args: Record<string, unknown>, idempotency_key: string) =>
      dispatch(callReq({ tool: "fleet.secrets.sync", args, caller: SECRETS_OIDC_CALLER, idempotency_key }), deps);

    // Oversized second entry must fail closed with 400 and leave the store empty.
    const oversized = "x".repeat(MAX_SECRET_VALUE_BYTES + 1);
    const badRes = await call(
      {
        entries: [
          { name: "m1.valid-first", value: "synthetic-value-1" },
          { name: "m1.too-large", value: oversized },
        ],
      },
      "m1-sync-oversized-1",
    );
    assert.equal(badRes.status, 400);
    const badBody = (await badRes.json()) as { error: string; message: string };
    assert.equal(badBody.error, "invalid_args");
    assert.match(badBody.message, /MAX_SECRET_VALUE_BYTES/);
    assert.equal(await store.get("m1.valid-first"), null);
    assert.equal(await store.get("m1.too-large"), null);
    assert.deepEqual(await store.listNames(), []);

    // Multi-byte UTF-8 value exceeding MAX_SECRET_VALUE_BYTES in bytes (even if .length <= cap) must also fail atomically.
    const multiByteOversized = "é".repeat(Math.floor(MAX_SECRET_VALUE_BYTES / 2) + 1);
    assert.ok(multiByteOversized.length <= MAX_SECRET_VALUE_BYTES);
    const badUtf8Res = await call(
      {
        entries: [
          { name: "m1.valid-before-utf8", value: "synthetic-value-2" },
          { name: "m1.utf8-too-large", value: multiByteOversized },
        ],
      },
      "m1-sync-utf8-1",
    );
    assert.equal(badUtf8Res.status, 400);
    assert.equal(await store.get("m1.valid-before-utf8"), null);
    assert.deepEqual(await store.listNames(), []);

    // Valid multi-entry sync succeeds and writes all entries.
    const okRes = await call(
      {
        entries: [
          { name: "m1.alpha", value: "synthetic-a" },
          { name: "m1.beta", value: "synthetic-b" },
        ],
      },
      "m1-sync-ok-1",
    );
    assert.equal(okRes.status, 200);
    const okBody = (await okRes.json()) as { ok: boolean; data: { written: string[]; count: number } };
    assert.equal(okBody.ok, true);
    assert.deepEqual(okBody.data.written, ["m1.alpha", "m1.beta"]);
    assert.equal(okBody.data.count, 2);
    assert.equal(await store.get("m1.alpha"), "synthetic-a");
    assert.equal(await store.get("m1.beta"), "synthetic-b");
  }),
);

test(
  "M1 oracle: fleet.oidc.grants.{list,upsert,delete} parity with GET /v1/oidc/grants (static_read, static_write, dynamic, count)",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const store = new FixtureSecretsStore();
    deps.secretsStore = store;
    const call = (tool: string, args: Record<string, unknown>, idempotency_key?: string) =>
      dispatch(
        callReq({ tool, args, caller: SECRETS_OIDC_CALLER, ...(idempotency_key ? { idempotency_key } : {}) }),
        deps,
      );

    // Initial list returns static_read, static_write, empty dynamic, and count=0.
    const initialRes = await call("fleet.oidc.grants.list", {});
    assert.equal(initialRes.status, 200);
    const initialBody = (await initialRes.json()) as {
      ok: boolean;
      data: {
        static_read: Array<{ repo: string; workflow: string; ref: string; events: string[]; names: string[] }>;
        static_write: Array<{ repo: string; workflow: string; ref: string; events: string[]; names: string[] }>;
        dynamic: Array<{ id: string; repo: string; workflow: string; mode: string; names: string[] }>;
        count: number;
      };
    };
    assert.equal(initialBody.ok, true);
    assert.ok(Array.isArray(initialBody.data.static_read) && initialBody.data.static_read.length > 0);
    assert.ok(Array.isArray(initialBody.data.static_write) && initialBody.data.static_write.length > 0);
    assert.deepEqual(initialBody.data.dynamic, []);
    assert.equal(initialBody.data.count, 0);

    // Upsert a dynamic grant end-to-end.
    const upsertRes = await call(
      "fleet.oidc.grants.upsert",
      {
        id: "m1-test-grant",
        repo: ALLOWED_REPO,
        workflow: "pm-service-deploy.yml",
        ref: "refs/heads/main",
        events: ["workflow_dispatch"],
        mode: "read",
        names: ["m1.alpha"],
        tools: ["fleet.secrets.exists"],
        description: "M1 parity test grant",
      },
      "m1-oidc-upsert-1",
    );
    assert.equal(upsertRes.status, 200);
    const upsertBody = (await upsertRes.json()) as { ok: boolean; data: { grant: { id: string; mode: string } } };
    assert.equal(upsertBody.ok, true);
    assert.equal(upsertBody.data.grant.id, "m1-test-grant");
    assert.equal(upsertBody.data.grant.mode, "read");

    // List now reflects the dynamic grant and count=1 alongside static_read and static_write.
    const afterUpsertRes = await call("fleet.oidc.grants.list", {});
    assert.equal(afterUpsertRes.status, 200);
    const afterUpsertBody = (await afterUpsertRes.json()) as typeof initialBody;
    assert.equal(afterUpsertBody.data.static_read.length, initialBody.data.static_read.length);
    assert.equal(afterUpsertBody.data.static_write.length, initialBody.data.static_write.length);
    assert.equal(afterUpsertBody.data.count, 1);
    assert.equal(afterUpsertBody.data.dynamic.length, 1);
    assert.equal(afterUpsertBody.data.dynamic[0]?.id, "m1-test-grant");

    // Delete the dynamic grant end-to-end.
    const deleteRes = await call("fleet.oidc.grants.delete", { id: "m1-test-grant" }, "m1-oidc-delete-1");
    assert.equal(deleteRes.status, 200);
    const deleteBody = (await deleteRes.json()) as { ok: boolean; data: { id: string; deleted: boolean } };
    assert.equal(deleteBody.ok, true);
    assert.equal(deleteBody.data.id, "m1-test-grant");
    assert.equal(deleteBody.data.deleted, true);

    // Deleting again returns deleted=false.
    const deleteMissingRes = await call("fleet.oidc.grants.delete", { id: "m1-test-grant" }, "m1-oidc-delete-2");
    assert.equal(deleteMissingRes.status, 200);
    const deleteMissingBody = (await deleteMissingRes.json()) as { data: { id: string; deleted: boolean } };
    assert.equal(deleteMissingBody.data.deleted, false);

    // List is back to empty dynamic and count=0 while keeping static_read / static_write.
    const finalRes = await call("fleet.oidc.grants.list", {});
    assert.equal(finalRes.status, 200);
    const finalBody = (await finalRes.json()) as typeof initialBody;
    assert.equal(finalBody.data.count, 0);
    assert.deepEqual(finalBody.data.dynamic, []);
    assert.equal(finalBody.data.static_read.length, initialBody.data.static_read.length);
    assert.equal(finalBody.data.static_write.length, initialBody.data.static_write.length);
  }),
);

test("git-push MCP oracle: commit.create (base64 + create_branch_from), commits.push, patch.apply (overlay + dry_run + 409), git.push (bundle + pack + main guard)", () =>
  withDb(async (d1) => {
    const { deps, gh } = await makeMcpEnv(d1);
    gh.seedFile(ALLOWED_REPO, {
      path: "README.md",
      ref: "main",
      content: "line1\nline2\n",
      sha: "f".repeat(40),
      size: 12,
    });

    const caller = {
      agent_id: "agt_git_push",
      seat: "seat-git",
      scopes: ["fleet:read", "fleet:pr:write"],
      repos: [ALLOWED_REPO],
      capabilities: [
        "fleet.repo.commit.create",
        "fleet.repo.commits.push",
        "fleet.repo.patch.apply",
        "fleet.repo.git.push",
      ],
    };

    const call = (tool: string, args: Record<string, unknown>, idempotencyKey: string) =>
      dispatch(callReq({ caller, tool, args, idempotency_key: idempotencyKey }), deps);

    // 1. commit.create with base64 + mode + create_branch_from
    const cRes = await call(
      "fleet.repo.commit.create",
      {
        repo: ALLOWED_REPO,
        branch: "feat/new-branch",
        create_branch_from: "main",
        message: "Add binary and script",
        author: { name: "Bot", email: "bot@example.com" },
        files: [
          { path: "bin/run.sh", content: "#!/bin/sh\necho ok\n", mode: "100755" },
          { path: "data/raw.bin", content: btoa("hello"), encoding: "base64" },
        ],
      },
      "gp-commit-1",
    );
    assert.equal(cRes.status, 200);
    const cBody = (await cRes.json()) as { data: { createdBranch: boolean; branch: string; commitSha: string } };
    assert.equal(cBody.data.createdBranch, true);
    assert.equal(cBody.data.branch, "feat/new-branch");

    // 2. commits.push refuses main
    const mainRefuse = await call(
      "fleet.repo.commits.push",
      {
        repo: ALLOWED_REPO,
        branch: "main",
        commits: [{ message: "bad", files: [{ path: "a.txt", content: "x" }] }],
      },
      "gp-commits-main",
    );
    assert.equal(mainRefuse.status, 400);

    // 3. commits.push chains 2 commits
    const pRes = await call(
      "fleet.repo.commits.push",
      {
        repo: ALLOWED_REPO,
        branch: "feat/multi",
        create_branch_from: "main",
        commits: [
          { message: "first", files: [{ path: "a.txt", content: "1\n" }] },
          { message: "second", files: [{ path: "a.txt", content: "2\n" }] },
        ],
      },
      "gp-commits-1",
    );
    assert.equal(pRes.status, 200);
    const pBody = (await pRes.json()) as { data: { commits: Array<{ commitSha: string; parentSha: string }> } };
    assert.equal(pBody.data.commits.length, 2);
    assert.equal(pBody.data.commits[1]!.parentSha, pBody.data.commits[0]!.commitSha);

    // 4. patch.apply multi-commit mbox with overlay (commit 2 edits commit 1's output)
    const mbox = [
      "From 1111111111111111111111111111111111111111 Mon Sep 17 00:00:00 2001",
      "From: Alice <alice@example.com>",
      "Subject: [PATCH 1/2] Update line2",
      "",
      "---",
      "diff --git a/README.md b/README.md",
      "--- a/README.md",
      "+++ b/README.md",
      "@@ -1,2 +1,2 @@",
      " line1",
      "-line2",
      "+line2-v1",
      "-- ",
      "2.45.0",
      "",
      "From 2222222222222222222222222222222222222222 Mon Sep 17 00:00:00 2001",
      "From: Alice <alice@example.com>",
      "Subject: [PATCH 2/2] Update line2 again",
      "",
      "---",
      "diff --git a/README.md b/README.md",
      "--- a/README.md",
      "+++ b/README.md",
      "@@ -1,2 +1,2 @@",
      " line1",
      "-line2-v1",
      "+line2-v2",
      "-- ",
      "2.45.0",
    ].join("\n");

    const dryRes = await call(
      "fleet.repo.patch.apply",
      { repo: ALLOWED_REPO, branch: "feat/patch", create_branch_from: "main", patch: mbox, dry_run: true },
      "gp-patch-dry",
    );
    assert.equal(dryRes.status, 200);
    const dryBody = (await dryRes.json()) as { data: { dry_run: boolean; commit_count: number } };
    assert.equal(dryBody.data.dry_run, true);
    assert.equal(dryBody.data.commit_count, 2);

    const patchRes = await call(
      "fleet.repo.patch.apply",
      { repo: ALLOWED_REPO, branch: "feat/patch", create_branch_from: "main", patch: mbox },
      "gp-patch-apply",
    );
    assert.equal(patchRes.status, 200);
    const patchBody = (await patchRes.json()) as { data: { commitSha?: string; commits: unknown[] } };
    assert.equal(patchBody.data.commits.length, 2);

    // 5. patch.apply returns 409 on context mismatch
    const badPatch = [
      "diff --git a/README.md b/README.md",
      "--- a/README.md",
      "+++ b/README.md",
      "@@ -1,2 +1,2 @@",
      " line1",
      "-does-not-match",
      "+replacement",
    ].join("\n");
    const badPatchRes = await call(
      "fleet.repo.patch.apply",
      { repo: ALLOWED_REPO, branch: "feat/patch-bad", create_branch_from: "main", patch: badPatch },
      "gp-patch-bad",
    );
    assert.equal(badPatchRes.status, 409);

    // 6. git.push with v2 git bundle and target_branch remap
    const shaNew = "5".repeat(40);
    const packStr = "PACK\x00\x00\x00\x02\x00\x00\x00\x00";
    const bundleB64 = btoa(`# v2 git bundle\n${shaNew} refs/heads/local\n\n${packStr}`);
    const bRes = await call(
      "fleet.repo.git.push",
      { repo: ALLOWED_REPO, bundle_base64: bundleB64, target_branch: "feat/from-bundle" },
      "gp-bundle-1",
    );
    assert.equal(bRes.status, 200);

    // 7. git.push refuses main
    const bMainRes = await call(
      "fleet.repo.git.push",
      { repo: ALLOWED_REPO, bundle_base64: bundleB64, target_branch: "main" },
      "gp-bundle-main",
    );
    assert.equal(bMainRes.status, 400);
  }));

test("git-http route oracle: /v1/git/* enforces auth, scope, capability, and refuses protected refs", () =>
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);

    // Unauthenticated 401
    const unauth = await dispatch(
      new Request(`https://fleet-hosted.internal/v1/git/${ALLOWED_REPO}/info/refs?service=git-upload-pack`),
      deps,
    );
    assert.equal(unauth.status, 401);

    // Authorized info/refs upload-pack
    const infoOk = await dispatch(
      bearerReq(
        `/v1/git/${ALLOWED_REPO}/info/refs?service=git-upload-pack&scopes=fleet:read&repos=${ALLOWED_REPO}`,
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    assert.equal(infoOk.status, 200);

    // Missing fleet:pr:write scope -> 403 for receive-pack
    const noScope = await dispatch(
      bearerReq(
        `/v1/git/${ALLOWED_REPO}/info/refs?service=git-receive-pack&scopes=fleet:read&repos=${ALLOWED_REPO}`,
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    assert.equal(noScope.status, 403);

    // Receive-pack targeting refs/heads/main -> 403 forbidden_ref
    const cmdLine = `${"0".repeat(40)} ${"1".repeat(40)} refs/heads/main\0report-status\n`;
    const pktBody = `${(cmdLine.length + 4).toString(16).padStart(4, "0")}${cmdLine}0000`;
    const mainPush = await dispatch(
      bearerReq(
        `/v1/git/${ALLOWED_REPO}/git-receive-pack?scopes=fleet:pr:write&repos=${ALLOWED_REPO}&capabilities=fleet.repo.git.push`,
        MCP_SERVICE_TOKEN,
        { method: "POST", body: pktBody },
      ),
      deps,
    );
    assert.equal(mainPush.status, 403);

    // Receive-pack targeting refs/heads/feat/ok -> 200
    const featLine = `${"0".repeat(40)} ${"1".repeat(40)} refs/heads/feat/ok\0report-status\n`;
    const featBody = `${(featLine.length + 4).toString(16).padStart(4, "0")}${featLine}0000`;
    const featPush = await dispatch(
      bearerReq(
        `/v1/git/${ALLOWED_REPO}/git-receive-pack?scopes=fleet:pr:write&repos=${ALLOWED_REPO}&capabilities=fleet.repo.git.push`,
        MCP_SERVICE_TOKEN,
        { method: "POST", body: featBody },
      ),
      deps,
    );
    assert.equal(featPush.status, 200);
  }));

test(
  "oracle: gha-oidc call to repo-less fleet.* tool does not spuriously inject repo or fail isRepoAllowed, while requiresRepo tool defaults repo",
  withDb(async (d1) => {
    const { deps } = await makeMcpEnv(d1);
    const oidcClaims = {
      iss: "https://token.actions.githubusercontent.com",
      repository: ALLOWED_REPO,
      ref: "refs/heads/feat/oidc-scoped",
      head_ref: "feat/oidc-scoped",
      workflow: "CI",
      actor: "github-actions[bot]",
      run_id: "777",
    };

    // Repo-less tool (requiresRepo: false) with empty caller.repos must NOT inject repo or fail 403
    const statusRes = await dispatch(
      callReq({
        tool: "fleet.enrollment.status",
        args: {},
        caller: {
          agent_id: "gha-oidc:repoless",
          seat: "gha-oidc",
          scopes: ["fleet:read"],
          repos: [],
          capabilities: ["fleet.enrollment.status"],
          oidc_issuer: "https://token.actions.githubusercontent.com",
          oidc_claims: oidcClaims,
        },
      }),
      deps,
    );
    assert.equal(statusRes.status, 200);

    // requiresRepo: true tool DOES default missing repo from oidc_claims.repository and succeeds when allowed
    const branchesRes = await dispatch(
      callReq({
        tool: "fleet.repo.branches.list",
        args: {},
        caller: {
          agent_id: "gha-oidc:repo",
          seat: "gha-oidc",
          scopes: ["fleet:read"],
          repos: [ALLOWED_REPO],
          capabilities: ["fleet.repo.branches.list"],
          oidc_issuer: "https://token.actions.githubusercontent.com",
          oidc_claims: oidcClaims,
        },
      }),
      deps,
    );
    assert.equal(branchesRes.status, 200);

    // requiresRepo: true tool with empty caller.repos still fails closed (403) because defaulted repo is checked
    const branchesDenied = await dispatch(
      callReq({
        tool: "fleet.repo.branches.list",
        args: {},
        caller: {
          agent_id: "gha-oidc:repo-denied",
          seat: "gha-oidc",
          scopes: ["fleet:read"],
          repos: [],
          capabilities: ["fleet.repo.branches.list"],
          oidc_issuer: "https://token.actions.githubusercontent.com",
          oidc_claims: oidcClaims,
        },
      }),
      deps,
    );
    assert.equal(branchesDenied.status, 403);
  }),
);

test(
  "oracle: #36394 mcpx-broker ceiling unions host/pool/agent scopes so consent-granted host.exec is listed",
  withDb(async (d1) => {
    const policyJson = JSON.stringify({
      "mcpx-broker": {
        scopes: ["fleet:read", "fleet:queue"],
        repos: [ALLOWED_REPO],
        capabilities: ["fleet.queue.enqueue"],
      },
    });
    const { deps } = await makeMcpEnv(d1, { policyJson, allowedRepos: ALLOWED_REPO });
    const res = await dispatch(
      bearerReq(
        "/v1/mcp/tools?scopes=hosts%3Aexec&capabilities=host.exec&repos=developing-today%2Fcode",
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    assert.equal(res.status, 200);
    const body = (await res.json()) as {
      caller: { scopes: string[]; capabilities: string[] };
      tools: Array<{ name: string }>;
    };
    assert.deepEqual(body.caller.scopes, ["hosts:exec"]);
    assert.deepEqual(body.caller.capabilities, ["host.exec"]);
    assert.equal(
      body.tools.some((t) => t.name === "host.exec"),
      true,
    );
    // fleet.* ceiling unchanged: fleet:pr:merge still intersected away
    const widened = await dispatch(
      bearerReq(
        "/v1/mcp/tools?scopes=fleet%3Apr%3Amerge&capabilities=fleet.pr.merge&repos=developing-today%2Fcode",
        MCP_SERVICE_TOKEN,
      ),
      deps,
    );
    const widenedBody = (await widened.json()) as { caller: { scopes: string[] } };
    assert.deepEqual(widenedBody.caller.scopes, []);
  }),
);
