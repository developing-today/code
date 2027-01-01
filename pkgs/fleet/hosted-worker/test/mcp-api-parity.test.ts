import assert from "node:assert/strict";
import { test } from "node:test";
import type { AuthDeps } from "../src/auth.ts";
import { FixtureBackfillRunStore } from "../src/backfill.ts";
import { configFromEnv } from "../src/config.ts";
import { FixtureDecisionsStore } from "../src/decisions-door.ts";
import { FixtureFeedStore } from "../src/feed-door.ts";
import { FixtureGitHubWriter } from "../src/github.ts";
import { callFleetTool, isForbiddenTool, type EffectiveMcpCaller } from "../src/mcp-tools.ts";
import { DYNAMIC_OIDC_GRANTS_KEY, FixtureSecretsStore } from "../src/secrets-door.ts";
import { FixtureSessionRegistry } from "../src/sessions.ts";
import { BINDING_A } from "./helpers.ts";

function makeCaller(overrides: Partial<EffectiveMcpCaller> = {}): EffectiveMcpCaller {
  return {
    agentId: "parity-tester",
    seat: "test",
    bindingId: BINDING_A,
    scopes: [
      "fleet:read",
      "fleet:queue",
      "fleet:queue:admin",
      "fleet:secrets:meta",
      "fleet:decisions",
      "fleet:feed",
      "fleet:kv",
    ],
    repos: ["developing-today/code"],
    capabilities: ["fleet.*"],
    ...overrides,
  };
}

function makeDeps(): AuthDeps {
  return {
    config: configFromEnv({}),
    secretsStore: new FixtureSecretsStore(),
    sessions: new FixtureSessionRegistry(),
    decisionsStore: new FixtureDecisionsStore(),
    feedStore: new FixtureFeedStore(),
    kvTenancyAuthority: {
      async appendMembership(event: { revision: number } & Record<string, unknown>) {
        return event;
      },
      async appendNamespaceOwnership(event: { revision: number } & Record<string, unknown>) {
        return event;
      },
    } as never,
    backfillRunStore: new FixtureBackfillRunStore(),
    githubProjects: new FixtureGitHubWriter(),
    githubItems: new FixtureGitHubWriter(),
    now: () => Date.parse("2026-12-31T00:00:00.000Z"),
  };
}

test("oracle: fleet.secrets.sync_status is allowlisted and returns metadata only without leaking values", async () => {
  assert.equal(isForbiddenTool("fleet.secrets.sync_status"), false);
  const deps = makeDeps();
  await deps.secretsStore!.put("alpha.token", "super-secret-value-never-leak");
  await deps.secretsStore!.put(DYNAMIC_OIDC_GRANTS_KEY, '{"grants":[]}');

  const res = await callFleetTool(deps, makeCaller(), { tool: "fleet.secrets.sync_status", args: {} });
  assert.equal(res.status, 200);
  const serialized = JSON.stringify(res.body);
  assert.equal(serialized.includes("super-secret-value-never-leak"), false);
  const data = res.body.data as { secret_count: number; names: string[]; dynamic_oidc_grants_present: boolean };
  assert.equal(data.secret_count, 1);
  assert.deepEqual(data.names, ["alpha.token"]);
  assert.equal(data.dynamic_oidc_grants_present, true);
});

test("oracle: fleet.sessions.{open,resolve,resume,close} lifecycle fixes swapped-arg bug in resolve", async () => {
  const deps = makeDeps();
  const caller = makeCaller();

  const opened = await callFleetTool(deps, caller, {
    tool: "fleet.sessions.open",
    idempotency_key: "sess-open-1",
    args: { lane: "code", model: "test-model" },
  });
  assert.equal(opened.status, 200);
  const sessionId = (opened.body.data as { session_id: string }).session_id;
  assert.match(sessionId, /^ses_[a-f0-9]{32}$/);

  const resolved = await callFleetTool(deps, caller, {
    tool: "fleet.sessions.resolve",
    args: { session_id: sessionId },
  });
  assert.equal(resolved.status, 200);
  assert.equal((resolved.body.data as { session_id: string }).session_id, sessionId);

  const resumed = await callFleetTool(deps, caller, {
    tool: "fleet.sessions.resume",
    args: { session_id: sessionId },
  });
  assert.equal(resumed.status, 200);

  const closed = await callFleetTool(deps, caller, {
    tool: "fleet.sessions.close",
    idempotency_key: "sess-close-1",
    args: { session_id: sessionId },
  });
  assert.equal(closed.status, 200);
  assert.ok((closed.body.data as { closed_at: string | null }).closed_at);

  // After close, resolve must fail closed with 409 session_closed
  await assert.rejects(
    () => callFleetTool(deps, caller, { tool: "fleet.sessions.resolve", args: { session_id: sessionId } }),
    (err: { status?: number; code?: string }) => err.status === 409 && err.code === "session_closed",
  );
});

test("oracle: fleet.decisions.{sets.create,draft.put,draft.get,sets.retire} and fleet.feed.publish delegate to door handlers", async () => {
  const deps = makeDeps();
  const caller = makeCaller();

  const created = await callFleetTool(deps, caller, {
    tool: "fleet.decisions.sets.create",
    idempotency_key: "dec-create-1",
    args: {
      payload: {
        setId: "parity-set-1",
        title: "Parity decision",
        items: [
          {
            ledgerId: "probe-item",
            title: "Probe item",
            links: ["https://github.com/developing-today/code/issues/18224"],
            questions: [
              {
                question: "Ship?",
                options: [
                  { id: "yes", label: "Yes" },
                  { id: "no", label: "No" },
                ],
                recommendedOptionIds: ["yes"],
              },
            ],
          },
        ],
      },
    },
  });
  assert.equal(created.status, 200);
  assert.equal((created.body.data as { setId: string }).setId, "parity-set-1");

  const draftPut = await callFleetTool(deps, caller, {
    tool: "fleet.decisions.draft.put",
    idempotency_key: "dec-draft-1",
    args: {
      set_id: "parity-set-1",
      draft: { updatedAt: "2026-12-31T00:00:00.000Z", questions: {}, bulk: [] },
    },
  });
  assert.equal(draftPut.status, 200);

  const draftGet = await callFleetTool(deps, caller, {
    tool: "fleet.decisions.draft.get",
    args: { set_id: "parity-set-1" },
  });
  assert.equal(draftGet.status, 200);

  const retired = await callFleetTool(deps, caller, {
    tool: "fleet.decisions.sets.retire",
    idempotency_key: "dec-retire-1",
    args: { set_id: "parity-set-1" },
  });
  assert.equal(retired.status, 200);
  assert.equal((retired.body.data as { retired: boolean }).retired, true);

  const feed = await callFleetTool(deps, caller, {
    tool: "fleet.feed.publish",
    idempotency_key: "feed-pub-1",
    args: {
      payload: { generatedAt: "2026-12-31T00:00:00.000Z", answers: [], decisionResolutions: [] },
    },
  });
  assert.equal(feed.status, 200);
  assert.equal((feed.body.data as { answers: number }).answers, 0);
});

test("oracle: fleet.kv.{memberships,namespace_owners} strip idempotency_key before door exactKeys check", async () => {
  const deps = makeDeps();
  const caller = makeCaller();

  const mem = await callFleetTool(deps, caller, {
    tool: "fleet.kv.memberships",
    idempotency_key: "kv-mem-1",
    args: {
      operation: "add",
      mutation_id: "mut-1",
      binding_id: BINDING_A,
      group_id: "grp-alpha",
      expected_revision: 0,
    },
  });
  assert.equal(mem.status, 200);
  assert.equal((mem.body.data as { revision: number }).revision, 1);

  const own = await callFleetTool(deps, caller, {
    tool: "fleet.kv.namespace_owners",
    idempotency_key: "kv-own-1",
    args: {
      operation: "assign",
      mutation_id: "mut-2",
      registry: "apps",
      namespace: "ns-alpha",
      owner_binding_id: BINDING_A,
      expected_revision: 0,
    },
  });
  assert.equal(own.status, 200);
  assert.equal((own.body.data as { revision: number }).revision, 1);
});

test("oracle: fleet.ingestion.{backfill.runs,sweep,divergence} enforce caller repo allowlist", async () => {
  const deps = makeDeps();
  const caller = makeCaller({ repos: ["developing-today/code"] });

  const runs = await callFleetTool(deps, caller, { tool: "fleet.ingestion.backfill.runs", args: {} });
  assert.equal(runs.status, 200);
  assert.equal((runs.body.data as { count: number }).count, 0);

  // Cross-repo request must fail closed 403
  await assert.rejects(
    () =>
      callFleetTool(deps, caller, {
        tool: "fleet.ingestion.sweep",
        idempotency_key: "ing-sweep-deny",
        args: { repos: ["other-org/forbidden"] },
      }),
    (err: { status?: number; code?: string }) => err.status === 403 && err.code === "forbidden_capability",
  );

  await assert.rejects(
    () =>
      callFleetTool(deps, caller, {
        tool: "fleet.ingestion.divergence",
        args: { repos: ["other-org/forbidden"] },
      }),
    (err: { status?: number; code?: string }) => err.status === 403 && err.code === "forbidden_capability",
  );
});
