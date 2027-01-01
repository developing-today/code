// Unit tests for Milestone M1: Fleet Hosted Backend Parity.
// Covers secrets metadata-only API & tools, git.security.cab /repos + checks mirror preference,
// Fleet queue parity & admin gating, auxiliary door tools, and GitHub/Git gap tools.

import assert from "node:assert/strict";
import test from "node:test";

import { FixtureSecretsStore, handleSecretsList } from "../src/secrets-door.ts";
import { HttpRehostClient, UnavailableRehostClient } from "../src/rehost-client.ts";
import {
  callFleetTool,
  FLEET_SCOPES,
  isForbiddenTool,
  listToolsForCaller,
  type EffectiveMcpCaller,
} from "../src/mcp-tools.ts";
import { FixtureQueueStore } from "../src/queue-store.ts";
import { FixtureDecisionsStore } from "../src/decisions-door.ts";
import { FixtureFeedStore } from "../src/feed-door.ts";
import { FixtureSessionRegistry } from "../src/sessions.ts";
import { MemoryMcpAuditStore } from "../src/mcp-audit-store.ts";
import { configFromEnv } from "../src/config.ts";
import { FailClosed } from "../src/errors.ts";
import type { AuthDeps, CallerContext } from "../src/auth.ts";
import type { GitHubMcpSurface } from "../src/github.ts";

const REPO = "developing-today/code";
const NOW_MS = Date.parse("2026-12-31T08:00:00Z");

function makeConfig() {
  return configFromEnv({
    RP_ISSUER: "https://id.example.test",
    RP_AUDIENCE: "fleet-hosted",
    RP_JWKS_URI: "https://id.example.test/.well-known/jwks.json",
    MCP_ALLOWED_REPOS: REPO,
  });
}

function makeCaller(overrides: Partial<EffectiveMcpCaller> = {}): EffectiveMcpCaller {
  return {
    agentId: "m1-test-agent",
    seat: "test-seat",
    bindingId: "acct-test",
    scopes: [...FLEET_SCOPES],
    repos: [REPO],
    capabilities: ["fleet.*"],
    ...overrides,
  };
}

function makeMeta() {
  return {
    source: "github_live" as const,
    stale: false,
    generatedAt: new Date(NOW_MS).toISOString(),
    etag: null,
    rateLimit: { remaining: 4999, limit: 5000, resetAt: "2026-12-31T09:00:00Z", used: 1 },
  };
}

function makeMockGitHub(overrides: Partial<GitHubMcpSurface> = {}): GitHubMcpSurface {
  const base: GitHubMcpSurface = {
    listBranches: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    listCommits: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    getCommit: async () => ({ data: null, meta: makeMeta() }),
    getFileContent: async () => ({ data: null, meta: makeMeta() }),
    listPullRequests: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    getPullRequest: async () => ({ data: null, meta: makeMeta() }),
    getPullRequestDiffSummary: async () => ({ data: null, meta: makeMeta() }),
    listPullRequestComments: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    listPullRequestReviews: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    listCheckRuns: async () => ({
      data: {
        ref: "abcdef1234567890",
        totalCount: 1,
        checkRuns: [
          {
            id: 101,
            name: "ci/live",
            status: "completed",
            conclusion: "success",
            detailsUrl: null,
            startedAt: null,
            completedAt: null,
          },
        ],
        commitStatusState: "success",
        statuses: [],
      },
      meta: makeMeta(),
    }),
    listIssues: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    getIssue: async () => ({ data: null, meta: makeMeta() }),
    listIssueCommentsMcp: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    getIssueGraph: async () => ({ data: null, meta: makeMeta() }),
    listWorkflowRunArtifacts: async () => ({ items: [], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    getRateLimit: async () => ({ remaining: 4999, limit: 5000, resetAt: "2026-12-31T09:00:00Z", used: 1 }),
    createIssue: async () => {
      throw new Error("unused");
    },
    updateIssue: async () => {
      throw new Error("unused");
    },
    postIssueCommentMcp: async () => {
      throw new Error("unused");
    },
    createPullRequest: async () => {
      throw new Error("unused");
    },
    updatePullRequest: async () => {
      throw new Error("unused");
    },
    postPullRequestComment: async () => {
      throw new Error("unused");
    },
    createPullRequestReview: async () => {
      throw new Error("unused");
    },
    mergePullRequest: async () => {
      throw new Error("unused");
    },
    createBranch: async () => {
      throw new Error("unused");
    },
    putFile: async () => {
      throw new Error("unused");
    },
    createCommit: async () => {
      throw new Error("unused");
    },
    deleteBranch: async () => {
      throw new Error("unused");
    },
    dispatchWorkflow: async () => {
      throw new Error("unused");
    },
    getWorkflowRun: async () => null,
    getWorkflowRunLogs: async () => null,
    getRepoMetadata: async (repo) => ({ data: { full_name: repo, default_branch: "main" }, meta: makeMeta() }),
    listLabels: async () => ({
      items: [{ name: "bug" }, { name: "held" }],
      page: 1,
      perPage: 50,
      hasNext: false,
      meta: makeMeta(),
    }),
    editIssueLabelsMcp: async (_repo, number, add, remove) => ({ number, add, remove, labels: add }),
    listMilestones: async () => ({
      items: [{ number: 1, title: "v1" }],
      page: 1,
      perPage: 30,
      hasNext: false,
      meta: makeMeta(),
    }),
    createMilestone: async (_repo, input) => ({ number: 2, title: input.title, state: input.state ?? "open" }),
    listAssignees: async () => ({
      items: [{ login: "octocat" }],
      page: 1,
      perPage: 30,
      hasNext: false,
      meta: makeMeta(),
    }),
    setIssueAssignees: async (_repo, number, assignees) => ({ number, assignees }),
    listReleases: async () => ({
      items: [{ tag_name: "v1.0.0" }],
      page: 1,
      perPage: 30,
      hasNext: false,
      meta: makeMeta(),
    }),
    listTags: async () => ({ items: [{ name: "v1.0.0" }], page: 1, perPage: 30, hasNext: false, meta: makeMeta() }),
    compareCommits: async (_repo, base, head) => ({
      data: { status: "ahead", base, head, ahead_by: 2 },
      meta: makeMeta(),
    }),
    getTree: async (_repo, ref) => ({
      data: { sha: ref, tree: [{ path: "README.md", type: "blob" }] },
      meta: makeMeta(),
    }),
    searchGitHub: async (kind, query) => ({
      items: [{ kind, query, id: 1 }],
      page: 1,
      perPage: 20,
      hasNext: false,
      meta: makeMeta(),
    }),
    listWorkflows: async () => ({
      items: [{ id: 1, name: "CI" }],
      page: 1,
      perPage: 30,
      hasNext: false,
      meta: makeMeta(),
    }),
    listWorkflowRuns: async () => ({
      items: [{ id: 55, status: "completed" }],
      page: 1,
      perPage: 30,
      hasNext: false,
      meta: makeMeta(),
    }),
    rerunWorkflowRun: async (_repo, runId) => ({ runId, rerunRequested: true }),
    cancelWorkflowRun: async (_repo, runId) => ({ runId, cancelRequested: true }),
    getRateLimitFull: async () => ({
      resources: { core: { remaining: 4999, limit: 5000 }, search: { remaining: 29, limit: 30 } },
    }),
  };
  return { ...base, ...overrides };
}

function makeDeps(overrides: Partial<AuthDeps> = {}): AuthDeps {
  return {
    config: makeConfig(),
    now: () => NOW_MS,
    secretsStore: new FixtureSecretsStore(),
    queueStore: new FixtureQueueStore(),
    decisionsStore: new FixtureDecisionsStore(),
    feedStore: new FixtureFeedStore(),
    sessions: new FixtureSessionRegistry(),
    mcpAuditStore: new MemoryMcpAuditStore(),
    rehostClient: new UnavailableRehostClient("offline"),
    githubMcp: makeMockGitHub(),
    ...overrides,
  };
}

test("M1 oracle: GET /v1/secrets/list returns sorted names and count only, never values", async () => {
  const store = new FixtureSecretsStore();
  await store.put("zeta.token", "SUPER-SECRET-VALUE-Z");
  await store.put("alpha.key", "SUPER-SECRET-VALUE-A");
  const deps = makeDeps({ secretsStore: store });
  const ctx: CallerContext = { kind: "service", bindingId: "acct-test", roles: [], serviceRoutes: ["secrets"] };

  const res = await handleSecretsList(new Request("https://fleet.test/v1/secrets/list"), ctx, deps);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("cache-control"), "no-store");
  const text = await res.text();
  assert.ok(!text.includes("SUPER-SECRET-VALUE"));
  const body = JSON.parse(text) as { names: string[]; count: number; route: string };
  assert.deepEqual(body.names, ["alpha.key", "zeta.token"]);
  assert.equal(body.count, 2);
  assert.equal(body.route, "cloudflare-secrets-door");

  await assert.rejects(
    () =>
      handleSecretsList(new Request("https://fleet.test/v1/secrets/list"), ctx, makeDeps({ secretsStore: undefined })),
    (err: unknown) => err instanceof FailClosed && err.status === 503,
  );
});

test("M1 oracle: isForbiddenTool allowlists only metadata-only secret tools and fleet.issue.labels.update", () => {
  assert.equal(isForbiddenTool("fleet.secrets.list"), false);
  assert.equal(isForbiddenTool("fleet.secrets.exists"), false);
  assert.equal(isForbiddenTool("fleet.issue.labels.update"), false);

  assert.equal(isForbiddenTool("fleet.secrets.lookup"), true);
  assert.equal(isForbiddenTool("secrets.export"), true);
  assert.equal(isForbiddenTool("fleet.secret.get"), true);
  assert.equal(isForbiddenTool("fleet.shell.exec"), true);
  assert.equal(isForbiddenTool("fleet.cmd.run"), true);
  assert.equal(isForbiddenTool("fleet.labels.write"), true);
  assert.equal(isForbiddenTool("project.write"), true);
});

test("M1 oracle: fleet.secrets.list and fleet.secrets.exists return metadata only and require fleet:secrets:meta", async () => {
  const store = new FixtureSecretsStore();
  await store.put("cf.api-token", "RAW-SECRET-XYZ");
  const deps = makeDeps({ secretsStore: store });

  await assert.rejects(
    () => callFleetTool(deps, makeCaller({ scopes: ["fleet:read"] }), { tool: "fleet.secrets.list" }),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );

  const listRes = await callFleetTool(deps, makeCaller({ scopes: ["fleet:secrets:meta"] }), {
    tool: "fleet.secrets.list",
  });
  assert.equal(listRes.body.ok, true);
  assert.equal(listRes.body.source, "secrets_meta");
  assert.deepEqual(listRes.body.data, { names: ["cf.api-token"], count: 1 });
  assert.ok(!JSON.stringify(listRes.body).includes("RAW-SECRET-XYZ"));

  const existsRes = await callFleetTool(deps, makeCaller({ scopes: ["fleet:secrets:meta"] }), {
    tool: "fleet.secrets.exists",
    args: { name: "cf.api-token" },
  });
  assert.deepEqual(existsRes.body.data, { name: "cf.api-token", exists: true });
  assert.ok(!JSON.stringify(existsRes.body).includes("RAW-SECRET-XYZ"));

  const missingRes = await callFleetTool(deps, makeCaller({ scopes: ["fleet:secrets:meta"] }), {
    tool: "fleet.secrets.exists",
    args: { name: "missing.key" },
  });
  assert.deepEqual(missingRes.body.data, { name: "missing.key", exists: false });
});

test("M1 oracle: HttpRehostClient.getRepos and fleet.replica.repos parse /api/v1/repos and checks.list supports mirror preference", async () => {
  const rehost = new HttpRehostClient("https://git.security.cab", {
    now: () => NOW_MS,
    fetchFn: async (url) => {
      if (url.endsWith("/api/v1/repos")) {
        return new Response(
          JSON.stringify({
            ok: true,
            service: "fleet-git-rehost",
            repos: [
              {
                repo: REPO,
                head: "deadbeef1234",
                head_ref: "refs/heads/main",
                generated_at: "2026-12-31T07:59:00Z",
                stale: false,
                read_only: true,
              },
            ],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.includes("/pulls/42/checks")) {
        return new Response(
          JSON.stringify({
            ok: true,
            repo: REPO,
            number: 42,
            source: "pulls_meta_manifest",
            completeness: "complete",
            generated_at: "2026-12-31T07:59:00Z",
            stale: false,
            head_sha: "abcdef123456",
            head_sha_mismatch: false,
            checks: [
              {
                id: 999,
                source: "check_run",
                name: "mirror-ci",
                app_slug: "github-actions",
                status: "completed",
                conclusion: "success",
                summary: null,
                details_url: null,
                started_at: null,
                completed_at: null,
                updated_at: null,
                head_sha: "abcdef123456",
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

  const deps = makeDeps({
    rehostClient: rehost,
    githubMcp: makeMockGitHub({
      listCheckRuns: async () => {
        throw new FailClosed(429, "rate_limited", "GitHub 429");
      },
    }),
  });

  const reposRes = await callFleetTool(deps, makeCaller(), { tool: "fleet.replica.repos" });
  assert.equal(reposRes.body.ok, true);
  assert.equal(reposRes.body.source, "rehost_mirror");
  const reposData = reposRes.body.data as { repos: { repo: string }[] };
  assert.equal(reposData.repos.length, 1);
  assert.equal(reposData.repos[0]!.repo, REPO);

  // Explicit mirror source
  const checksMirror = await callFleetTool(deps, makeCaller(), {
    tool: "fleet.repo.checks.list",
    args: { repo: REPO, ref: "abcdef123456", pull_number: 42, source: "mirror" },
  });
  assert.equal(checksMirror.body.source, "rehost_mirror");
  assert.equal((checksMirror.body.data as { checks: { name: string }[] }).checks[0]!.name, "mirror-ci");

  // Auto fallback on 429
  const checksAuto = await callFleetTool(deps, makeCaller(), {
    tool: "fleet.repo.checks.list",
    args: { repo: REPO, ref: "abcdef123456", pull_number: 42, source: "auto" },
  });
  assert.equal(checksAuto.body.source, "rehost_mirror");

  // Explicit github refuses mirror fallback
  await assert.rejects(
    () =>
      callFleetTool(deps, makeCaller(), {
        tool: "fleet.repo.checks.list",
        args: { repo: REPO, ref: "abcdef123456", pull_number: 42, source: "github" },
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 429,
  );
});

test("M1 oracle: Fleet Queue parity tools enforce fleet:queue vs fleet:queue:admin", async () => {
  const deps = makeDeps();
  const opCaller = makeCaller({ scopes: ["fleet:queue"] });
  const adminCaller = makeCaller({ scopes: ["fleet:queue", "fleet:queue:admin"] });

  const health = await callFleetTool(deps, opCaller, { tool: "fleet.queue.health" });
  assert.equal(health.body.ok, true);
  assert.equal(health.body.source, "queue_d1");

  const list = await callFleetTool(deps, opCaller, { tool: "fleet.queue.list", args: { limit: 10 } });
  assert.equal(list.body.ok, true);

  const metrics = await callFleetTool(deps, opCaller, { tool: "fleet.queue.outbox.metrics" });
  assert.equal(metrics.body.ok, true);

  // Admin verb refused via fleet.queue.verb without fleet:queue:admin
  await assert.rejects(
    () =>
      callFleetTool(deps, opCaller, {
        tool: "fleet.queue.verb",
        idempotency_key: "verb-cancel-1",
        args: { verb: "cancel", payload: { task_id: 1 } },
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );

  // Admin tool refused without fleet:queue:admin
  await assert.rejects(
    () =>
      callFleetTool(deps, opCaller, {
        tool: "fleet.queue.cancel",
        idempotency_key: "cancel-1",
        args: { task_id: 1 },
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );

  // Permitted with fleet:queue:admin
  const repair = await callFleetTool(deps, adminCaller, {
    tool: "fleet.queue.repair",
    idempotency_key: "repair-1",
    args: { payload: {} },
  });
  assert.equal(repair.body.source, "queue_d1");
});

test("M1 oracle: auxiliary doors (decisions, feed, bridge, kv) and GitHub gap tools including PROTECTED_LABELS guard", async () => {
  const sent: unknown[] = [];
  const deps = makeDeps({
    bridge: {
      agents: async () => [{ id: "agent-a" }],
      messages: async () => [{ id: "msg-1", body: "hi" }],
      send: async (input) => {
        sent.push(input);
        return { ok: true, id: "msg-2" };
      },
    },
    kvPrimary: {
      pipeline: async (body) => ({ status: 200, body: { echoed: body } }),
    },
  });
  const caller = makeCaller();

  // Decisions / Feed / Bridge / KV
  const dec = await callFleetTool(deps, caller, { tool: "fleet.decisions.sets.list" });
  assert.equal(dec.body.ok, true);
  assert.equal(dec.body.source, "decisions");

  const feedHealth = await callFleetTool(deps, caller, { tool: "fleet.feed.health" });
  assert.equal(feedHealth.body.ok, true);
  assert.equal(feedHealth.body.source, "feed");

  const agents = await callFleetTool(deps, caller, { tool: "fleet.bridge.agents" });
  assert.equal(agents.body.source, "bridge");
  const send = await callFleetTool(deps, caller, {
    tool: "fleet.bridge.send",
    idempotency_key: "bridge-1",
    args: { to: ["agent-a"], body: "ping" },
  });
  assert.equal(send.body.ok, true);
  assert.equal(sent.length, 1);

  const kv = await callFleetTool(deps, caller, {
    tool: "fleet.kv.pipeline",
    idempotency_key: "kv-1",
    args: { requests: [{ type: "execute", stmt: { sql: "SELECT 1" } }] },
  });
  assert.equal(kv.body.ok, true);
  assert.equal(kv.body.source, "kv");

  // Protected label guard on fleet.issue.labels.update
  const nonAdmin = makeCaller({ scopes: ["fleet:issue:write"] });
  await assert.rejects(
    () =>
      callFleetTool(deps, nonAdmin, {
        tool: "fleet.issue.labels.update",
        idempotency_key: "lbl-1",
        args: { repo: REPO, number: 12, add: ["ready"], remove: ["held"] },
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "protected_label_refused",
  );

  const lblAdmin = await callFleetTool(deps, caller, {
    tool: "fleet.issue.labels.update",
    idempotency_key: "lbl-2",
    args: { repo: REPO, number: 12, add: ["ready"], remove: ["held"] },
  });
  assert.equal(lblAdmin.body.ok, true);

  // GitHub gap reads/writes
  for (const [toolName, args] of [
    ["fleet.repo.metadata", { repo: REPO }],
    ["fleet.repo.labels.list", { repo: REPO }],
    ["fleet.repo.milestones.list", { repo: REPO }],
    ["fleet.repo.assignees.list", { repo: REPO }],
    ["fleet.repo.releases.list", { repo: REPO }],
    ["fleet.repo.tags.list", { repo: REPO }],
    ["fleet.repo.compare", { repo: REPO, base: "main", head: "HEAD" }],
    ["fleet.repo.tree", { repo: REPO, ref: "main", recursive: true }],
    ["fleet.github.search", { kind: "issues", query: "is:open" }],
    ["fleet.actions.workflows.list", { repo: REPO }],
    ["fleet.actions.runs.list", { repo: REPO }],
    ["fleet.github.rate_limit", {}],
  ] as const) {
    const r = await callFleetTool(deps, caller, { tool: toolName, args });
    assert.equal(r.body.ok, true, `${toolName} should succeed`);
  }

  const rerun = await callFleetTool(deps, caller, {
    tool: "fleet.actions.runs.rerun",
    idempotency_key: "rerun-1",
    args: { repo: REPO, run_id: 55 },
  });
  assert.equal(rerun.body.ok, true);

  const cancel = await callFleetTool(deps, caller, {
    tool: "fleet.actions.runs.cancel",
    idempotency_key: "cancel-run-1",
    args: { repo: REPO, run_id: 55 },
  });
  assert.equal(cancel.body.ok, true);

  const tools = listToolsForCaller(caller);
  assert.ok(tools.length >= 80, `expected >= 80 tools, got ${tools.length}`);
});
