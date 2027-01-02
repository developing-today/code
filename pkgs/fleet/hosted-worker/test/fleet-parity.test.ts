// Comprehensive oracle-named test suite for Milestone M4 (P1-5):
// Full fleet binary <-> HTTP <-> MCP parity across fleet-hosted.
//
// Covers:
// - All 24 new MCP tools (schema registration, scope enforcement, genuine execution, error handling)
// - Preservation of origin/main's 3 host.local_mcp.{servers,search,call} tools (#36468)
// - Total 196 unique MCP tools (125 FLEET_TOOLS + 71 EXTENDED_HOST_POOL_AGENT_TOOLS)
// - capabilities.ts promoting the `fleet` door to "live" with accurate mounted routes
// - resolveEffectiveCaller preserving fleet:{dispatch,orgs,deploy,cert,remote} for mcpx-broker
// - Real fleet.orgs.list / fleet.orgs.sync (GitHub App installations + D1/memory cache, zero hardcoded arrays)
// - Corresponding HTTP routes across /v1/fleet/*, /v1/actions-exec/*, /v1/bridge/*,
//   /v1/kv/*, /v1/queue/*, /v1/hosts/*, and /v1/pools/*

import assert from "node:assert/strict";
import { test } from "node:test";
import { MemoryActionsExecStore } from "../src/actions-exec-store.ts";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import type { BridgeSurface } from "../src/bridge.ts";
import { configFromEnv } from "../src/config.ts";
import { EXTENDED_HOST_POOL_AGENT_TOOLS, getExtendedToolDef } from "../src/extended-mcp-tools.ts";
import { D1FleetParityStore, MemoryFleetParityStore } from "../src/fleet-parity-store.ts";
import { FixtureGitHubWriter } from "../src/github.ts";
import { MemoryHostsStore } from "../src/hosts.ts";
import { MemoryHostTelemetryStore } from "../src/host-telemetry-store.ts";
import { FLEET_SCOPES, FLEET_TOOLS, resolveEffectiveCaller } from "../src/mcp-tools.ts";
import { FixtureQueueStore } from "../src/queue-store.ts";
import { dispatch } from "../src/router.ts";
import { bytesToB64url } from "../src/stamp-sig.ts";
import { withDb } from "./d1-double.ts";
import { AUDIENCE, BINDING_A, ISSUER, bearerReq, makeHarness } from "./helpers.ts";

const REPO = "developing-today/code";
const OTHER_REPO = "other-org/other-repo";
const NOW_MS = Date.parse("2027-01-02T04:00:00Z");

const NEW_24_TOOLS: ReadonlyArray<{
  name: string;
  requiredScope: string;
  mutating: boolean;
}> = [
  { name: "fleet.agent.next", requiredScope: "fleet:read", mutating: false },
  { name: "fleet.agent.shortlist.add", requiredScope: "fleet:queue", mutating: true },
  { name: "fleet.agent.shortlist.list", requiredScope: "fleet:read", mutating: false },
  { name: "fleet.agent.shortlist.remove", requiredScope: "fleet:queue", mutating: true },
  { name: "fleet.cert.doctor", requiredScope: "fleet:cert", mutating: false },
  { name: "fleet.cert.explain", requiredScope: "fleet:cert", mutating: false },
  { name: "fleet.cert.inventory", requiredScope: "fleet:cert", mutating: false },
  { name: "fleet.cert.verify", requiredScope: "fleet:cert", mutating: false },
  { name: "fleet.dispatch.enqueue", requiredScope: "fleet:dispatch", mutating: true },
  { name: "fleet.dispatch.launch", requiredScope: "fleet:dispatch", mutating: true },
  { name: "fleet.dispatch_test.scan", requiredScope: "fleet:dispatch", mutating: false },
  { name: "fleet.dispatch_test.submit", requiredScope: "fleet:dispatch", mutating: true },
  { name: "fleet.orgs.sync", requiredScope: "fleet:orgs", mutating: true },
  { name: "fleet.remote.add", requiredScope: "fleet:remote", mutating: true },
  { name: "fleet.remote.remove", requiredScope: "fleet:remote", mutating: true },
  { name: "host.commander.exec", requiredScope: "hosts:exec", mutating: true },
  { name: "host.commander.list_dir", requiredScope: "hosts:exec", mutating: false },
  { name: "host.commander.process_kill", requiredScope: "hosts:exec", mutating: true },
  { name: "host.commander.process_list", requiredScope: "hosts:exec", mutating: false },
  { name: "host.commander.read_file", requiredScope: "hosts:exec", mutating: false },
  { name: "host.commander.write_file", requiredScope: "hosts:exec", mutating: true },
  { name: "host.transport.set", requiredScope: "hosts:admin", mutating: true },
  { name: "pool.member.drain", requiredScope: "pools:write", mutating: true },
  { name: "pool.update", requiredScope: "pools:write", mutating: true },
];

const LOCAL_MCP_3_TOOLS = [
  { name: "host.local_mcp.servers", requiredScope: "hosts:read", mutating: false },
  { name: "host.local_mcp.search", requiredScope: "hosts:read", mutating: false },
  { name: "host.local_mcp.call", requiredScope: "hosts:exec", mutating: true },
] as const;

const ALL_PARITY_SCOPES = [
  ...FLEET_SCOPES,
  "hosts:read",
  "hosts:write",
  "hosts:exec",
  "hosts:admin",
  "pools:read",
  "pools:write",
  "agents:read",
  "agents:run",
];

async function makeParityHarness(overrides: Partial<AuthDeps> = {}) {
  const h = await makeHarness();
  const tenancyJson = JSON.stringify({
    subjects: [
      { issuer: ISSUER, subject: "user-sub-1", binding_id: BINDING_A, active: true },
      { issuer: ISSUER, subject: "agent-sub-1", binding_id: BINDING_A, active: true },
    ],
    service_tokens: [
      {
        sha256: await sha256Hex("svc-mcpx-token"),
        binding_id: BINDING_A,
        routes: ["mcp-tools", "fleet", "hosts", "bridge", "kv", "queue"],
        active: true,
        label: "mcpx-broker",
      },
      {
        sha256: await sha256Hex("svc-secrets-only"),
        binding_id: BINDING_A,
        routes: ["secrets"],
        active: true,
        label: "secrets-only",
      },
    ],
  });
  const config = configFromEnv({
    RP_ISSUER: ISSUER,
    RP_AUDIENCE: AUDIENCE,
    RP_JWKS_URI: `${ISSUER}/.well-known/jwks.json`,
    TENANCY_FIXTURE_JSON: tenancyJson,
    MCP_SERVICE_POLICIES_JSON: JSON.stringify({
      "mcpx-broker": {
        // Deliberately legacy policy that only lists fleet:read + fleet.repo.*
        // to verify resolveEffectiveCaller unions fleet:{dispatch,orgs,deploy,cert,remote}
        // and hosts/pools/agents scopes.
        scopes: ["fleet:read", "fleet:queue", "fleet:bridge", "fleet:kv"],
        repos: [REPO],
        capabilities: ["fleet.repo.*", "fleet.queue.*", "fleet.bridge.*", "fleet.kv.*"],
      },
    }),
  });
  const github = new FixtureGitHubWriter();
  const githubMcp = Object.assign(Object.create(Object.getPrototypeOf(github)), github, {
    listWorkflowRuns: async (_repo: string, opts: { status?: string }) => ({
      items: opts.status === "in_progress" ? [{ id: 1 }] : [],
      page: 1,
      perPage: 50,
      hasNext: false,
      meta: {
        source: "github_live" as const,
        stale: false,
        generatedAt: new Date(NOW_MS).toISOString(),
        etag: null,
        rateLimit: null,
      },
    }),
  });
  const hostsStore = new MemoryHostsStore(false);
  const fleetParityStore = new MemoryFleetParityStore();
  const hostTelemetryStore = new MemoryHostTelemetryStore();
  const queueStore = new FixtureQueueStore();
  const actionsExecStore = new MemoryActionsExecStore();
  const bridge: BridgeSurface = {
    send: async (input) => ({ ok: true, id: "msg-1", to: input.to }),
    agents: async () => ({ ok: true, agents: [] }),
    messages: async () => ({ ok: true, messages: [] }),
    health: async () => ({ ok: true, status: "healthy" }),
    pipeline: async () => ({ ok: true, items: [] }),
    notesPost: async (input) => ({ ok: true, note: { id: "note-1", ...input } }),
  };
  const deps: AuthDeps = {
    ...h.deps,
    config,
    githubWriter: github,
    githubMcp,
    hostsStore,
    fleetParityStore,
    hostTelemetryStore,
    queueStore,
    actionsExecStore,
    bridge,
    now: () => NOW_MS,
    ...overrides,
  };
  const rpToken = await h.sign(h.rpPayload());
  return { h, deps, github, hostsStore, fleetParityStore, queueStore, bridge, rpToken };
}

function mcpCallReq(
  token: string,
  toolName: string,
  args: Record<string, unknown>,
  callerOverrides: Record<string, unknown> = {},
): Request {
  return new Request("https://fleet-hosted.test/v1/mcp/tools/call", {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({
      name: toolName,
      arguments: args,
      caller: {
        agent_id: "parity-test-agent",
        seat: "parity-seat",
        scopes: ALL_PARITY_SCOPES,
        repos: [REPO],
        capabilities: ["fleet.*", "host.*", "pool.*", "agent.*"],
        ...callerOverrides,
      },
    }),
  });
}

test("oracle: MCP tool catalog registers exactly 196 unique tools including all 24 new P1-5 tools and all 3 origin/main host.local_mcp.* tools", () => {
  const combined = [...FLEET_TOOLS, ...EXTENDED_HOST_POOL_AGENT_TOOLS];
  const uniqueNames = new Set(combined.map((t) => t.name));
  assert.equal(FLEET_TOOLS.length, 125);
  assert.equal(EXTENDED_HOST_POOL_AGENT_TOOLS.length, 71);
  assert.equal(combined.length, 196);
  assert.equal(
    uniqueNames.size,
    196,
    "tool names must be unique across FLEET_TOOLS and EXTENDED_HOST_POOL_AGENT_TOOLS",
  );

  for (const spec of NEW_24_TOOLS) {
    const def = getExtendedToolDef(spec.name);
    assert.ok(def, `expected tool ${spec.name} to be registered`);
    assert.equal(def.requiredScope, spec.requiredScope, `scope mismatch for ${spec.name}`);
    assert.equal(def.mutating, spec.mutating, `mutating flag mismatch for ${spec.name}`);
    assert.ok(def.description.length > 10, `description missing for ${spec.name}`);
    assert.equal(def.inputSchema["type"], "object", `inputSchema.type must be object for ${spec.name}`);
  }

  for (const spec of LOCAL_MCP_3_TOOLS) {
    const def = getExtendedToolDef(spec.name);
    assert.ok(def, `expected origin/main tool ${spec.name} (#36468) to be preserved`);
    assert.equal(def.requiredScope, spec.requiredScope, `scope mismatch for ${spec.name}`);
    assert.equal(def.mutating, spec.mutating, `mutating flag mismatch for ${spec.name}`);
  }
});

test("oracle: GET /capabilities promotes the fleet door to state=live and lists all mounted parity routes", async () => {
  const { deps } = await makeParityHarness();
  const res = await dispatch(new Request("https://fleet-hosted.test/capabilities"), deps);
  assert.equal(res.status, 200);
  const doc = (await res.json()) as {
    doors: Array<{ id: string; state: string; routes: string[] }>;
  };
  const byId = new Map(doc.doors.map((d) => [d.id, d]));

  const fleetDoor = byId.get("fleet");
  assert.ok(fleetDoor, "fleet door must exist in /capabilities");
  assert.equal(fleetDoor.state, "live");
  for (const expectedRoute of [
    "GET /v1/fleet/orgs",
    "POST /v1/fleet/orgs/sync",
    "GET /v1/fleet/deploy/registry",
    "POST /v1/fleet/deploy/plan",
    "GET /v1/fleet/cert/inventory",
    "GET /v1/fleet/cert/doctor",
    "POST /v1/fleet/cert/explain",
    "POST /v1/fleet/cert/verify",
    "GET /v1/fleet/agent/next",
    "GET /v1/fleet/agent/shortlist",
    "POST /v1/fleet/agent/shortlist",
    "DELETE /v1/fleet/agent/shortlist/:id",
    "POST /v1/fleet/dispatch/launch",
    "POST /v1/fleet/dispatch/enqueue",
    "GET /v1/fleet/dispatch-test/scan",
    "POST /v1/fleet/dispatch-test/submit",
    "POST /v1/fleet/remote",
    "DELETE /v1/fleet/remote/:name",
    "POST /v1/actions-exec/open",
  ]) {
    assert.ok(fleetDoor.routes.includes(expectedRoute), `fleet door routes missing ${expectedRoute}`);
  }

  const hostsDoor = byId.get("hosts");
  assert.equal(hostsDoor?.state, "live");
  assert.ok(hostsDoor?.routes.includes("PUT /v1/hosts/:id/transports"));
  assert.ok(hostsDoor?.routes.includes("POST /v1/hosts/commander/exec"));
  assert.ok(hostsDoor?.routes.includes("POST /v1/pools/:id/members/:host_id/drain"));

  const bridgeDoor = byId.get("bridge");
  assert.equal(bridgeDoor?.state, "live");
  assert.ok(bridgeDoor?.routes.includes("GET /v1/bridge/pipeline"));
  assert.ok(bridgeDoor?.routes.includes("POST /v1/bridge/notes"));

  const kvDoor = byId.get("kv");
  assert.equal(kvDoor?.state, "live");
  assert.ok(kvDoor?.routes.includes("POST /v1/kv/get"));
  assert.ok(kvDoor?.routes.includes("GET /v1/kv/namespaces"));

  const queueDoor = byId.get("queue");
  assert.equal(queueDoor?.state, "live");
  assert.ok(queueDoor?.routes.includes("POST /v1/queue/history"));
  assert.ok(queueDoor?.routes.includes("POST /v1/queue/verify-disposition"));
});

test("oracle: resolveEffectiveCaller preserves fleet:{dispatch,orgs,deploy,cert,remote} for mcpx-broker even when legacy MCP_SERVICE_POLICIES_JSON omits them", () => {
  const config = configFromEnv({
    SERVICE_TOKENS_JSON: JSON.stringify([
      { label: "mcpx-broker", token: "tok", binding_id: "acct-1", routes: ["mcp-tools"] },
    ]),
    MCP_SERVICE_POLICIES_JSON: JSON.stringify({
      "mcpx-broker": {
        scopes: ["fleet:read"],
        repos: [REPO],
        capabilities: ["fleet.repo.*"],
      },
    }),
  });
  const req = new Request("https://fleet-hosted.test/v1/mcp/tools/call", { method: "POST" });
  const effective = resolveEffectiveCaller(
    req,
    { kind: "service", bindingId: "acct-1", serviceLabel: "mcpx-broker", routes: ["mcp-tools"] },
    {
      agent_id: "agent-1",
      scopes: [
        "fleet:read",
        "fleet:dispatch",
        "fleet:orgs",
        "fleet:deploy",
        "fleet:cert",
        "fleet:remote",
        "hosts:exec",
      ],
      repos: [REPO],
      capabilities: [
        "fleet.dispatch.launch",
        "fleet.orgs.sync",
        "fleet.deploy.plan",
        "fleet.cert.verify",
        "fleet.remote.add",
        "host.commander.exec",
      ],
    },
    config,
  );
  for (const scope of ["fleet:dispatch", "fleet:orgs", "fleet:deploy", "fleet:cert", "fleet:remote", "hosts:exec"]) {
    assert.ok(effective.scopes.includes(scope), `mcpx-broker effective scopes must retain ${scope}`);
  }
  for (const cap of [
    "fleet.dispatch.launch",
    "fleet.orgs.sync",
    "fleet.deploy.plan",
    "fleet.cert.verify",
    "fleet.remote.add",
    "host.commander.exec",
  ]) {
    assert.ok(effective.capabilities.includes(cap), `mcpx-broker effective capabilities must retain ${cap}`);
  }
});

test(
  "oracle: fleet.orgs.list and fleet.orgs.sync query real GitHub org discovery and persist to D1FleetParityStore (never a hardcoded 3-element array)",
  withDb(async (d1) => {
    const d1ParityStore = new D1FleetParityStore(d1);
    const { deps, github, rpToken } = await makeParityHarness({ fleetParityStore: d1ParityStore });

    // Empty initially: must return 0 orgs, NOT a hardcoded 3-element list!
    const emptyRes = await dispatch(bearerReq("/v1/fleet/orgs", rpToken), deps);
    assert.equal(emptyRes.status, 200);
    const emptyBody = (await emptyRes.json()) as { ok: boolean; source: string; count: number; orgs: unknown[] };
    assert.equal(emptyBody.ok, true);
    assert.equal(emptyBody.source, "github_live");
    assert.equal(emptyBody.count, 0);
    assert.deepEqual(emptyBody.orgs, []);

    // Seed real orgs in GitHub writer and sync via MCP fleet.orgs.sync
    github.seedOrg({ login: "acme-alpha", id: 1001, type: "Organization", installation_id: 42 });
    github.seedOrg({ login: "beta-labs", id: 1002, type: "Organization", installation_id: 43 });

    const syncRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.orgs.sync", {}), deps);
    assert.equal(syncRes.status, 200);
    const syncBody = (await syncRes.json()) as {
      ok: boolean;
      source: string;
      count: number;
      orgs: Array<{ login: string }>;
    };
    assert.equal(syncBody.ok, true);
    assert.equal(syncBody.source, "github_live");
    assert.equal(syncBody.count, 2);
    assert.deepEqual(
      syncBody.orgs.map((o) => o.login),
      ["acme-alpha", "beta-labs"],
    );

    // Cached-only read via HTTP GET /v1/fleet/orgs?cached_only=true reads from D1
    const cachedRes = await dispatch(bearerReq("/v1/fleet/orgs?cached_only=true", rpToken), deps);
    assert.equal(cachedRes.status, 200);
    const cachedBody = (await cachedRes.json()) as {
      ok: boolean;
      source: string;
      stale: boolean;
      orgs: Array<{ login: string }>;
    };
    assert.equal(cachedBody.source, "cache");
    assert.equal(cachedBody.stale, false);
    assert.deepEqual(
      cachedBody.orgs.map((o) => o.login),
      ["acme-alpha", "beta-labs"],
    );

    // Sync fails closed 503 when githubMcp is unconfigured
    const noGhDeps: AuthDeps = { ...deps, githubMcp: undefined };
    const failRes = await dispatch(bearerReq("/v1/fleet/orgs/sync", rpToken, { method: "POST" }), noGhDeps);
    assert.equal(failRes.status, 503);
  }),
);

test("oracle: fleet.cert.{inventory,doctor,explain,verify} and /v1/fleet/cert/* execute real WebCrypto Ed25519 verification and inspection", async () => {
  const kp = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  const pubRaw = new Uint8Array(await crypto.subtle.exportKey("raw", kp.publicKey));
  const pubB64 = bytesToB64url(pubRaw);
  const message = "fleet-parity-ed25519-oracle-message";
  const sigBuf = await crypto.subtle.sign({ name: "Ed25519" }, kp.privateKey, new TextEncoder().encode(message));
  const sigB64 = bytesToB64url(new Uint8Array(sigBuf));

  const { deps, rpToken } = await makeParityHarness();
  deps.config.stamp.verifyKeys = new Map([["k-test-1", pubRaw]]);

  // 1. fleet.cert.doctor via MCP
  const docRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.cert.doctor", {}), deps);
  assert.equal(docRes.status, 200);
  const docBody = (await docRes.json()) as { webcrypto_ready: boolean; checks: Array<{ name: string; ok: boolean }> };
  assert.equal(docBody.webcrypto_ready, true);
  assert.ok(docBody.checks.some((c) => c.name === "webcrypto_ed25519_selfcheck" && c.ok));

  // 2. fleet.cert.inventory via MCP
  const invRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.cert.inventory", {}), deps);
  assert.equal(invRes.status, 200);
  const invBody = (await invRes.json()) as {
    ok: boolean;
    verify_keys: Array<{ key_id: string; sha256_fingerprint: string }>;
  };
  assert.equal(invBody.ok, true);
  assert.equal(invBody.verify_keys.length, 1);
  assert.equal(invBody.verify_keys[0]?.key_id, "k-test-1");
  assert.equal(invBody.verify_keys[0]?.sha256_fingerprint.length, 64);

  // 3. fleet.cert.explain via MCP (raw public key & stamp_sig) and HTTP (PEM)
  const expKeyRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.cert.explain", { public_key_b64url: pubB64 }),
    deps,
  );
  assert.equal(expKeyRes.status, 200);
  const expKeyBody = (await expKeyRes.json()) as { format: string; matching_configured_keys: string[] };
  assert.equal(expKeyBody.format, "ed25519_raw_public_key");
  assert.deepEqual(expKeyBody.matching_configured_keys, ["stamp:k-test-1"]);

  const expSigRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.cert.explain", { stamp_sig: `v1.ed25519.k-test-1.${sigB64}` }),
    deps,
  );
  assert.equal(expSigRes.status, 200);
  const expSigBody = (await expSigRes.json()) as { format: string; key_id: string; configured_verify_key: boolean };
  assert.equal(expSigBody.format, "stamp_sig");
  assert.equal(expSigBody.key_id, "k-test-1");
  assert.equal(expSigBody.configured_verify_key, true);

  // 4. fleet.cert.verify via MCP (valid signature -> true, tampered message -> false)
  const verOk = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.cert.verify", {
      message,
      signature_b64url: sigB64,
      key_id: "k-test-1",
    }),
    deps,
  );
  assert.equal(verOk.status, 200);
  assert.equal(((await verOk.json()) as { verified: boolean }).verified, true);

  const verBad = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.cert.verify", {
      message: "tampered-message",
      signature_b64url: sigB64,
      key_id: "k-test-1",
    }),
    deps,
  );
  assert.equal(verBad.status, 200);
  assert.equal(((await verBad.json()) as { verified: boolean }).verified, false);

  // 5. HTTP GET /v1/fleet/cert/algorithms & /v1/fleet/cert/profile & error handling
  const algRes = await dispatch(bearerReq("/v1/fleet/cert/algorithms", rpToken), deps);
  assert.equal(algRes.status, 200);
  assert.ok(((await algRes.json()) as { algorithms: string[] }).algorithms.includes("Ed25519"));

  const badProf = await dispatch(bearerReq("/v1/fleet/cert/profile?role=invalid", rpToken), deps);
  assert.equal(badProf.status, 400);

  // 6. Scope enforcement: caller without fleet:cert is refused 403
  const noScope = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.cert.doctor", {}, { scopes: ["fleet:read"] }),
    deps,
  );
  assert.equal(noScope.status, 403);
});

test("oracle: fleet.agent.shortlist.{add,list,remove} and fleet.agent.next obey priority ladder (bridge -> shortlist -> queue -> none) and repo scoping", async () => {
  const { deps, rpToken } = await makeParityHarness();

  // Initially empty -> selected_source = "none"
  const nextEmpty = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.agent.next", {}), deps);
  assert.equal(nextEmpty.status, 200);
  assert.equal(((await nextEmpty.json()) as { selected_source: string }).selected_source, "none");

  // Add shortlist items via MCP and HTTP
  const addLow = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.agent.shortlist.add", {
      id: "sl-low",
      title: "Lower priority task",
      repo: REPO,
      priority: 50,
    }),
    deps,
  );
  assert.equal(addLow.status, 201);
  const addLowBody = (await addLow.json()) as { item: { id: string; added_by: string } };
  assert.equal(addLowBody.item.added_by, "parity-test-agent");

  const addHigh = await dispatch(
    bearerReq("/v1/fleet/agent/shortlist", rpToken, {
      method: "POST",
      body: JSON.stringify({ id: "sl-high", title: "Urgent task", priority: 10 }),
    }),
    deps,
  );
  assert.equal(addHigh.status, 201);

  // Unauthorized repo in shortlist add via MCP is rejected 403
  const badRepo = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.agent.shortlist.add", {
      title: "Unauthorized repo item",
      repo: OTHER_REPO,
    }),
    deps,
  );
  assert.equal(badRepo.status, 403);

  // List returns priority-ordered items
  const listRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.agent.shortlist.list", {}), deps);
  assert.equal(listRes.status, 200);
  const listBody = (await listRes.json()) as { items: Array<{ id: string }> };
  assert.deepEqual(
    listBody.items.map((i) => i.id),
    ["sl-high", "sl-low"],
  );

  // fleet.agent.next selects highest-priority shortlist item
  const nextSl = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.agent.next", {}), deps);
  assert.equal(nextSl.status, 200);
  const nextSlBody = (await nextSl.json()) as { selected_source: string; next: { id: string } };
  assert.equal(nextSlBody.selected_source, "shortlist");
  assert.equal(nextSlBody.next.id, "sl-high");

  // Remove via MCP and HTTP
  const remHigh = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.agent.shortlist.remove", { id: "sl-high" }), deps);
  assert.equal(remHigh.status, 200);

  const remLow = await dispatch(bearerReq("/v1/fleet/agent/shortlist/sl-low", rpToken, { method: "DELETE" }), deps);
  assert.equal(remLow.status, 200);

  // Removing nonexistent item returns 404
  const remMissing = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.agent.shortlist.remove", { id: "does-not-exist" }),
    deps,
  );
  assert.equal(remMissing.status, 404);
});

test("oracle: fleet.dispatch.{launch,enqueue} and fleet.dispatch_test.{scan,submit} enforce repo authorization, profiles, and queue wiring", async () => {
  const { deps, rpToken } = await makeParityHarness();

  // 1. fleet.dispatch.launch (workflow mode)
  const launchRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.dispatch.launch", {
      repo: REPO,
      workflow_id: "fleet-hosted-worker-tests.yml",
      ref: "main",
    }),
    deps,
  );
  assert.equal(launchRes.status, 200);
  const launchBody = (await launchRes.json()) as { ok: boolean; mode: string; workflow_id: string };
  assert.equal(launchBody.ok, true);
  assert.equal(launchBody.mode, "workflow");
  assert.equal(launchBody.workflow_id, "fleet-hosted-worker-tests.yml");

  // Repo authorization refusal on launch
  const launchDeny = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.dispatch.launch", {
      repo: OTHER_REPO,
      workflow_id: "fleet-hosted-worker-tests.yml",
    }),
    deps,
  );
  assert.equal(launchDeny.status, 403);

  // 2. fleet.dispatch.enqueue -> enqueues real task in QueueStore
  const enqRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.dispatch.enqueue", {
      queue: "repo-health",
      repo: REPO,
      packet: {
        title: "Parity enqueue test",
        priority: 30,
        dedupe_key: "repo-health:v1:fix:developing-today/code:issue:99901",
        payload: {
          schema: "repo-task/v1",
          kind: "small_fix",
          repo: REPO,
          issue: { number: 99901 },
          problem: "verify fleet.dispatch.enqueue creates a real queued task",
          priority_reason: "parity test",
          evidence: ["https://example.test/parity"],
          acceptance: ["task is enqueued"],
          tests: ["npm test"],
          context_refs: [],
          scope: { include: ["pkgs/fleet/hosted-worker"], exclude: ["docs"] },
          risk: { level: "low", flags: [] },
          timebox_minutes: 45,
          dedupe: { checked_at: "2027-01-02T04:00:00Z", basis: "parity test fixture" },
        },
      },
    }),
    deps,
  );
  assert.equal(enqRes.status, 200);
  const enqBody = (await enqRes.json()) as { ok: boolean; enqueue: { ok: boolean; task?: { id: number } } };
  assert.equal(enqBody.ok, true);
  assert.equal(enqBody.enqueue.ok, true);

  // 3. fleet.dispatch_test.scan via MCP & HTTP
  const scanRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.dispatch_test.scan", { repo: REPO }), deps);
  assert.equal(scanRes.status, 200);
  const scanBody = (await scanRes.json()) as {
    ok: boolean;
    available_profiles: string[];
    github_runs: { repo: string; total_active: number };
  };
  assert.equal(scanBody.ok, true);
  assert.ok(scanBody.available_profiles.includes("hosted-worker-tests"));
  assert.equal(scanBody.github_runs.repo, REPO);

  // 4. fleet.dispatch_test.submit (valid profile + invalid profile 400 + disallowed input 400)
  const subOk = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.dispatch_test.submit", {
      repo: REPO,
      profile: "hosted-worker-tests",
      ref: "main",
      inputs: { filter: "fleet-parity" },
    }),
    deps,
  );
  assert.equal(subOk.status, 200);
  const subBody = (await subOk.json()) as { ok: boolean; profile: string; workflow_id: string };
  assert.equal(subBody.ok, true);
  assert.equal(subBody.profile, "hosted-worker-tests");
  assert.equal(subBody.workflow_id, "fleet-hosted-worker-tests.yml");

  const subBadProfile = await dispatch(
    bearerReq("/v1/fleet/dispatch-test/submit", rpToken, {
      method: "POST",
      body: JSON.stringify({ repo: REPO, profile: "nonexistent-profile" }),
    }),
    deps,
  );
  assert.equal(subBadProfile.status, 400);

  const subBadInput = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.dispatch_test.submit", {
      repo: REPO,
      profile: "hosted-worker-tests",
      inputs: { forbidden_key: "nope" },
    }),
    deps,
  );
  assert.equal(subBadInput.status, 400);

  // 5. HTTP GET /v1/fleet/dispatch/status & /v1/fleet/deploy/registry & POST /v1/fleet/deploy/plan
  const statusRes = await dispatch(bearerReq("/v1/fleet/dispatch/status", rpToken), deps);
  assert.equal(statusRes.status, 200);
  const planRes = await dispatch(
    bearerReq("/v1/fleet/deploy/plan", rpToken, {
      method: "POST",
      body: JSON.stringify({ paths: ["pkgs/fleet/hosted-worker/src/router.ts"] }),
    }),
    deps,
  );
  assert.equal(planRes.status, 200);
  const planBody = (await planRes.json()) as { affected_units: Array<{ name: string }> };
  assert.deepEqual(
    planBody.affected_units.map((u) => u.name),
    ["fleet-hosted"],
  );
});

test("oracle: fleet.remote.{add,remove}, host.transport.set, pool.update, and pool.member.drain execute genuine HostsStore mutations via MCP and HTTP", async () => {
  const { deps, hostsStore, rpToken } = await makeParityHarness();

  // 1. fleet.remote.add via MCP (also strips client_secret)
  const addRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "fleet.remote.add", {
      name: "box-parity-1",
      hostname: "box-parity-1.internal",
      client_secret: "must-be-stripped",
      capabilities: ["shell", "desktop_commander"],
    }),
    deps,
  );
  assert.equal(addRes.status, 201);
  const addBody = (await addRes.json()) as { ok: boolean; remote: { host_id: string } };
  assert.equal(addBody.ok, true);
  assert.equal(addBody.remote.host_id, "box-parity-1");

  // HTTP GET /v1/fleet/remote/stats & /v1/fleet/remote/:name
  const statsRes = await dispatch(bearerReq("/v1/fleet/remote/stats", rpToken), deps);
  assert.equal(statsRes.status, 200);
  const statsBody = (await statsRes.json()) as { total: number; telemetry_backend: string };
  assert.equal(statsBody.total, 1);
  assert.equal(statsBody.telemetry_backend, "ephemeral_memory");

  // 2. host.transport.set via MCP (upsert + remove) and HTTP PUT /v1/hosts/:id/transports
  const setTrRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "host.transport.set", {
      host: "box-parity-1",
      transport: {
        id: "dc-primary",
        kind: "desktop_commander",
        url: "https://dc.box-parity-1.test",
        priority: 10,
      },
    }),
    deps,
  );
  assert.equal(setTrRes.status, 200);
  const setTrBody = (await setTrRes.json()) as { host: { transports: Array<{ id: string; kind: string }> } };
  assert.equal(setTrBody.host.transports.length, 1);
  assert.equal(setTrBody.host.transports[0]?.id, "dc-primary");

  // Invalid transport kind returns 400
  const badTrRes = await dispatch(
    bearerReq("/v1/hosts/box-parity-1/transports", rpToken, {
      method: "PUT",
      body: JSON.stringify({ transport: { id: "bad", kind: "carrier_pigeon" } }),
    }),
    deps,
  );
  assert.equal(badTrRes.status, 400);

  // 3. Create pool, add member, then test pool.update and pool.member.drain via MCP & HTTP
  await hostsStore.upsertPool({
    pool_id: "pool-parity",
    name: "Initial Pool",
    description: "",
    enabled: true,
    auto_enroll: false,
    max_session_age_sec: 1800,
    required_capabilities: [],
    wanted_capabilities: [],
    excluded_capabilities: [],
    members: [{ host_id: "box-parity-1", weight: 1, drained: false }],
    rr_cursor: 0,
    created_at: new Date(NOW_MS).toISOString(),
    updated_at: new Date(NOW_MS).toISOString(),
  });

  const updPoolRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "pool.update", {
      pool_id: "pool-parity",
      name: "Updated Parity Pool",
      auto_enroll: true,
      required_capabilities: ["desktop_commander"],
    }),
    deps,
  );
  assert.equal(updPoolRes.status, 200);
  const updPoolBody = (await updPoolRes.json()) as { pool: { name: string; auto_enroll: boolean } };
  assert.equal(updPoolBody.pool.name, "Updated Parity Pool");
  assert.equal(updPoolBody.pool.auto_enroll, true);

  const drainRes = await dispatch(
    mcpCallReq("svc-mcpx-token", "pool.member.drain", {
      pool_id: "pool-parity",
      host_id: "box-parity-1",
      drained: true,
    }),
    deps,
  );
  assert.equal(drainRes.status, 200);
  const drainBody = (await drainRes.json()) as { pool: { members: Array<{ host_id: string; drained: boolean }> } };
  assert.equal(drainBody.pool.members[0]?.drained, true);

  // Undrain via HTTP POST /v1/pools/:id/members/:host_id/drain
  const undrainRes = await dispatch(
    bearerReq("/v1/pools/pool-parity/members/box-parity-1/drain", rpToken, {
      method: "POST",
      body: JSON.stringify({ drained: false }),
    }),
    deps,
  );
  assert.equal(undrainRes.status, 200);
  assert.equal(
    ((await undrainRes.json()) as { pool: { members: Array<{ drained: boolean }> } }).pool.members[0]?.drained,
    false,
  );

  // 4. fleet.remote.remove via MCP
  const rmRes = await dispatch(mcpCallReq("svc-mcpx-token", "fleet.remote.remove", { name: "box-parity-1" }), deps);
  assert.equal(rmRes.status, 200);
  assert.equal(((await rmRes.json()) as { deleted: string }).deleted, "box-parity-1");
});

test("oracle: all 6 host.commander.* tools and all 3 host.local_mcp.* tools dispatch genuinely over host transports and enforce validation + scopes", async () => {
  const { deps, hostsStore, rpToken } = await makeParityHarness();
  await hostsStore.upsertHost({
    host_id: "dc-host",
    hostname: "dc-host.local",
    display_name: "DC Host",
    status: "online",
    enabled: true,
    purposes: {
      builds: true,
      desktop_commander: true,
      mcpx_bridge: true,
      agents: true,
      shell: true,
      git: true,
      services: true,
    },
    capabilities: {
      desktop_commander: { enabled: true, present: true, poolable: true, verified: true, config: {} },
      mcpx_bridge: { enabled: true, present: true, poolable: true, verified: true, config: {} },
      shell: { enabled: true, present: true, poolable: true, verified: true, config: {} },
    },
    transports: [
      { id: "t-dc", kind: "desktop_commander", enabled: true, priority: 10, url: "https://dc.example.test" },
      { id: "t-cf", kind: "cloudflare_tunnel", enabled: true, priority: 20, url: "https://cf.example.test" },
    ],
    tags: [],
    expected_capabilities: [],
    disallow_extra_capabilities: false,
    created_at: new Date(NOW_MS).toISOString(),
    updated_at: new Date(NOW_MS).toISOString(),
  });

  const captured: Array<{ url: string; body: Record<string, unknown> }> = [];
  const origFetch = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    const body = typeof init?.body === "string" ? (JSON.parse(init.body) as Record<string, unknown>) : {};
    captured.push({ url, body });
    return new Response(JSON.stringify({ ok: true, result: { echoed: body } }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;

  try {
    const commanderCases: Array<{
      tool: string;
      args: Record<string, unknown>;
      expectedDcTool: string;
    }> = [
      { tool: "host.commander.exec", args: { host: "dc-host", command: "echo hi" }, expectedDcTool: "start_process" },
      { tool: "host.commander.read_file", args: { host: "dc-host", path: "/tmp/a.txt" }, expectedDcTool: "read_file" },
      {
        tool: "host.commander.write_file",
        args: { host: "dc-host", path: "/tmp/a.txt", content: "hello", mode: "rewrite" },
        expectedDcTool: "write_file",
      },
      { tool: "host.commander.list_dir", args: { host: "dc-host", path: "/tmp" }, expectedDcTool: "list_directory" },
      { tool: "host.commander.process_list", args: { host: "dc-host" }, expectedDcTool: "list_processes" },
      { tool: "host.commander.process_kill", args: { host: "dc-host", pid: 4242 }, expectedDcTool: "kill_process" },
    ];

    for (const c of commanderCases) {
      const res = await dispatch(mcpCallReq("svc-mcpx-token", c.tool, c.args), deps);
      assert.equal(res.status, 200, `${c.tool} must return 200`);
      const last = captured.at(-1);
      assert.ok(last, `${c.tool} must invoke upstream transport fetch`);
      const rpcParams = last.body["params"] as { name?: string } | undefined;
      assert.equal(
        rpcParams?.name ?? last.body["tool"],
        c.expectedDcTool,
        `${c.tool} must map to Desktop Commander ${c.expectedDcTool}`,
      );
    }

    // HTTP route parity for typed commander
    const httpCmd = await dispatch(
      bearerReq("/v1/hosts/commander/process-list", rpToken, {
        method: "POST",
        body: JSON.stringify({ host: "dc-host" }),
      }),
      deps,
    );
    assert.equal(httpCmd.status, 200);

    // Invalid pid rejected 400
    const badPid = await dispatch(
      mcpCallReq("svc-mcpx-token", "host.commander.process_kill", { host: "dc-host", pid: 0 }),
      deps,
    );
    assert.equal(badPid.status, 400);

    // Missing hosts:exec scope rejected 403
    const noExecScope = await dispatch(
      mcpCallReq(
        "svc-mcpx-token",
        "host.commander.exec",
        { host: "dc-host", command: "id" },
        { scopes: ["hosts:read"] },
      ),
      deps,
    );
    assert.equal(noExecScope.status, 403);

    // Preserved origin/main host.local_mcp.{servers,search,call} tools execute cleanly
    for (const localCase of [
      { tool: "host.local_mcp.servers", args: { host: "dc-host" } },
      { tool: "host.local_mcp.search", args: { host: "dc-host", query: "git" } },
      { tool: "host.local_mcp.call", args: { host: "dc-host", server: "local-git", tool: "status", arguments: {} } },
    ]) {
      const res = await dispatch(mcpCallReq("svc-mcpx-token", localCase.tool, localCase.args), deps);
      assert.equal(res.status, 200, `${localCase.tool} must remain functional after origin/main merge`);
    }
  } finally {
    globalThis.fetch = origFetch;
  }
});

test("oracle: HTTP parity routes for /v1/bridge/*, /v1/kv/*, /v1/queue/*, and /v1/actions-exec/* enforce door scoping and execute genuine logic", async () => {
  const { deps, rpToken } = await makeParityHarness();

  // Auth enforcement: unauthenticated 401 and wrong-door service token 403
  const unauth = await dispatch(new Request("https://fleet-hosted.test/v1/fleet/orgs"), deps);
  assert.equal(unauth.status, 401);

  const wrongDoor = await dispatch(
    new Request("https://fleet-hosted.test/v1/fleet/orgs", {
      headers: { authorization: "Bearer svc-secrets-only" },
    }),
    deps,
  );
  assert.equal(wrongDoor.status, 403);

  // Bridge parity routes
  const bridgeHealth = await dispatch(bearerReq("/v1/bridge/health", rpToken), deps);
  assert.equal(bridgeHealth.status, 200);
  const bridgePipeline = await dispatch(bearerReq("/v1/bridge/pipeline?surface=fleet", rpToken), deps);
  assert.equal(bridgePipeline.status, 200);
  const bridgeNotes = await dispatch(
    bearerReq("/v1/bridge/notes", rpToken, {
      method: "POST",
      body: JSON.stringify({ to: "agent-a", note: "parity note" }),
    }),
    deps,
  );
  assert.equal(bridgeNotes.status, 201);

  // KV ergonomic routes fail closed 503 when KV primary is unconfigured
  const kvGet = await dispatch(
    bearerReq("/v1/kv/get", rpToken, {
      method: "POST",
      body: JSON.stringify({ namespace: "default", key: "k1" }),
    }),
    deps,
  );
  assert.equal(kvGet.status, 503);

  // Queue composite routes
  const qHistory = await dispatch(
    bearerReq("/v1/queue/history", rpToken, { method: "POST", body: JSON.stringify({ task_id: 1, limit: 5 }) }),
    deps,
  );
  assert.equal(qHistory.status, 200);
  const qModels = await dispatch(
    bearerReq("/v1/queue/models", rpToken, { method: "POST", body: JSON.stringify({}) }),
    deps,
  );
  assert.equal(qModels.status, 200);

  // Ergonomic /v1/actions-exec/* alias routes through queueStore (queue verb validation error proves live wiring)
  const aeOpenBad = await dispatch(
    bearerReq("/v1/actions-exec/open", rpToken, { method: "POST", body: JSON.stringify({}) }),
    deps,
  );
  assert.equal(aeOpenBad.status, 200);
  const aeOpenBody = (await aeOpenBad.json()) as { ok: boolean; exit: number };
  assert.equal(aeOpenBody.ok, false);
  assert.equal(aeOpenBody.exit, 2);
});

test("oracle: PATCH /v1/pools/:id and POST /v1/pools/:id/members/:host_id/drain reject non-object and malformed JSON with 400 without mutating state", async () => {
  const { deps, hostsStore, rpToken } = await makeParityHarness();
  await hostsStore.upsertPool({
    pool_id: "pool-strict",
    name: "Strict Pool",
    description: "original",
    enabled: true,
    auto_enroll: false,
    max_session_age_sec: 1800,
    required_capabilities: [],
    wanted_capabilities: [],
    excluded_capabilities: [],
    members: [{ host_id: "host-strict-1", weight: 1, drained: false }],
    rr_cursor: 0,
    created_at: new Date(NOW_MS).toISOString(),
    updated_at: new Date(NOW_MS).toISOString(),
  });

  // PATCH /v1/pools/:id must reject null, [], "str", and malformed JSON with 400
  for (const rawBody of ["null", "[]", '"str"', "{bad json"]) {
    const res = await dispatch(
      bearerReq("/v1/pools/pool-strict", rpToken, {
        method: "PATCH",
        body: rawBody,
      }),
      deps,
    );
    assert.equal(res.status, 400, `PATCH /v1/pools/:id must return 400 for body ${rawBody}`);
  }
  const poolAfterBadPatch = await hostsStore.getPool("pool-strict");
  assert.equal(poolAfterBadPatch?.name, "Strict Pool");
  assert.equal(poolAfterBadPatch?.description, "original");

  // POST /v1/pools/:id/members/:host_id/drain must reject malformed JSON, non-objects, and non-boolean drained with 400 WITHOUT mutating drain state
  for (const rawBody of ["{bad json", "null", "[]", '"str"', JSON.stringify({ drained: "yes" })]) {
    const res = await dispatch(
      bearerReq("/v1/pools/pool-strict/members/host-strict-1/drain", rpToken, {
        method: "POST",
        body: rawBody,
      }),
      deps,
    );
    assert.equal(res.status, 400, `POST /v1/pools/:id/members/:host_id/drain must return 400 for body ${rawBody}`);
    const afterBad = await hostsStore.getPool("pool-strict");
    assert.equal(afterBad?.members[0]?.drained, false, `drain state must remain false after rejected body ${rawBody}`);
  }

  // Empty body defaults drained = true
  const emptyDrainRes = await dispatch(
    bearerReq("/v1/pools/pool-strict/members/host-strict-1/drain", rpToken, {
      method: "POST",
    }),
    deps,
  );
  assert.equal(emptyDrainRes.status, 200);
  const emptyDrainBody = (await emptyDrainRes.json()) as {
    ok: boolean;
    pool: { members: Array<{ host_id: string; drained: boolean }> };
  };
  assert.equal(emptyDrainBody.ok, true);
  assert.equal(emptyDrainBody.pool.members[0]?.drained, true);

  // Explicit { drained: false } undrains cleanly
  const undrainRes = await dispatch(
    bearerReq("/v1/pools/pool-strict/members/host-strict-1/drain", rpToken, {
      method: "POST",
      body: JSON.stringify({ drained: false }),
    }),
    deps,
  );
  assert.equal(undrainRes.status, 200);
  const undrainBody = (await undrainRes.json()) as {
    ok: boolean;
    pool: { members: Array<{ host_id: string; drained: boolean }> };
  };
  assert.equal(undrainBody.ok, true);
  assert.equal(undrainBody.pool.members[0]?.drained, false);
});
