import assert from "node:assert/strict";
import test from "node:test";

import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import {
  configFromEnv,
  type AuthenticateHostClientResult,
  type McpxClientHostConfig,
  type PmManagedAuthorityBinding,
} from "../src/config.ts";
import { D1HostsStore } from "../src/d1-hosts-store.ts";
import {
  MAX_RELAY_GRAPH_VISITS,
  dispatchHostAction,
  pickHostTransport,
  probeTransport,
  resolveRelayHop,
  runCapabilitySelfTest,
} from "../src/host-dispatch.ts";
import { evaluateWatchAgainstTelemetry, resolveHostSession } from "../src/host-sessions.ts";
import {
  MemoryHostTelemetryStore,
  NeonHttpTelemetryStore,
  SupabasePostgrestTelemetryStore,
  TursoHranaTelemetryStore,
  resolveHostTelemetryStore,
} from "../src/host-telemetry-store.ts";
import {
  MemoryHostsStore,
  buildDefaultAmdHost,
  registerOrCheckinHost,
  selectBestHostMatch,
  selectHostFromPool,
  type HostPool,
  type HostRecord,
} from "../src/hosts.ts";
import { dispatch } from "../src/router.ts";
import { sanitizeHostClientTransports, stripClientSecretDeep } from "../src/routes/hosts.ts";
import { FixtureSecretsStore } from "../src/secrets-door.ts";
import { buildDeps } from "../src/worker.ts";
import { withRestartableDb } from "./d1-double.ts";
import { BINDING_A, QUEUE_SERVICE_TOKEN, bearerReq, makeHarness } from "./helpers.ts";

function makeDeps(hostsStore: MemoryHostsStore, telemetryStore: MemoryHostTelemetryStore): AuthDeps {
  return {
    config: configFromEnv({}),
    hostsStore,
    hostTelemetryStore: telemetryStore,
  };
}

test("oracle: MemoryHostsStore seeds amd-6 offline with 4 transports and secret names only", async () => {
  const store = new MemoryHostsStore(true);
  const hosts = await store.listHosts();
  assert.equal(hosts.length, 1);
  const amd = hosts[0]!;
  assert.equal(amd.host_id, "amd-6");
  assert.equal(amd.hostname, "amd");
  assert.equal(amd.status, "offline");
  assert.equal(amd.enabled, true);
  assert.equal(amd.capabilities.desktop_commander?.enabled, true);
  assert.equal(amd.capabilities.opencode?.enabled, true);
  assert.equal(amd.capabilities.mcpx_bridge?.poolable, false);
  const kinds = new Set(amd.transports.map((t) => t.kind));
  assert.equal(kinds.has("cloudflare_tunnel"), true);
  assert.equal(kinds.has("tailscale_relay"), true);
  assert.equal(kinds.has("ssh_relay"), true);
  assert.equal(kinds.has("desktop_commander"), true);
});

test("oracle: multi-container checkin deduplicates colliding hostnames, flags missing expected caps, enforces disallow_extra_capabilities, and auto-enrolls pools", async () => {
  const store = new MemoryHostsStore(true);
  const now = "2026-12-31T10:00:00.000Z";
  const pool: HostPool = {
    pool_id: "builders",
    name: "Builders",
    description: "",
    enabled: true,
    required_capabilities: ["shell", "builds"],
    wanted_capabilities: ["opencode"],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: true,
    max_session_age_sec: 3600,
    members: [],
    created_at: now,
    updated_at: now,
  };
  await store.upsertPool(pool);

  const first = await registerOrCheckinHost(
    store,
    {
      hostname: "worker",
      client_id: "mcpx_shared",
      instance_id: "container-a",
      capabilities: ["shell", "builds", "gpu"],
      expected_capabilities: ["shell", "builds", "opencode"],
      disallow_extra_capabilities: true,
    },
    now,
  );
  assert.equal(first.created, true);
  assert.equal(first.deduplicated, false);
  assert.equal(first.host.host_id, "worker");
  assert.equal(first.host.capabilities.gpu, undefined);
  assert.equal(
    first.warnings.some((w) => w.code === "missing_expected_capability" && w.capability === "opencode"),
    true,
  );
  assert.equal(
    first.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "gpu"),
    true,
  );
  assert.deepEqual(first.enrolled_pools, ["builders"]);

  const second = await registerOrCheckinHost(
    store,
    {
      hostname: "worker",
      client_id: "mcpx_shared",
      instance_id: "container-b",
      capabilities: ["shell", "builds", "opencode"],
      expected_capabilities: ["shell", "builds"],
      disallow_extra_capabilities: false,
    },
    now,
  );
  assert.equal(second.created, true);
  assert.equal(second.deduplicated, true);
  assert.notEqual(second.host.host_id, "worker");
  assert.equal(second.host.host_id.startsWith("worker-"), true);
  assert.deepEqual(second.enrolled_pools, ["builders"]);
});

test("oracle: pool selection picks least-busy host, bonuses wanted capabilities, and rejects non-poolable capabilities", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const now = "2026-12-31T10:00:00.000Z";

  await registerOrCheckinHost(store, { host_id: "h1", hostname: "h1", capabilities: ["shell", "mcpx_bridge"] }, now);
  await registerOrCheckinHost(store, { host_id: "h2", hostname: "h2", capabilities: ["shell", "opencode"] }, now);
  await store.upsertPool({
    pool_id: "general",
    name: "General",
    description: "",
    enabled: true,
    required_capabilities: ["shell"],
    wanted_capabilities: ["opencode"],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: true,
    max_session_age_sec: 3600,
    members: [
      { host_id: "h1", drained: false, weight: 1, auto_enrolled: false, added_at: now },
      { host_id: "h2", drained: false, weight: 1, auto_enrolled: false, added_at: now },
    ],
    created_at: now,
    updated_at: now,
  });

  await telemetry.ingest({
    host_id: "h1",
    hostname: "h1",
    captured_at: now,
    cpu: { total_cores: 8, total_util_pct: 80 },
    ram: { total_bytes: 100, used_bytes: 70, free_bytes: 30, used_pct: 70 },
  });
  await telemetry.ingest({
    host_id: "h2",
    hostname: "h2",
    captured_at: now,
    cpu: { total_cores: 8, total_util_pct: 10 },
    ram: { total_bytes: 100, used_bytes: 20, free_bytes: 80, used_pct: 20 },
  });

  const picked = await selectHostFromPool(store, telemetry, "general", { capability: "shell" });
  assert.equal(picked.ok, true);
  if (picked.ok) {
    assert.equal(picked.host.host_id, "h2");
  }

  const nonPoolable = await selectHostFromPool(store, telemetry, "general", { capability: "mcpx_bridge" });
  assert.equal(nonPoolable.ok, false);
  if (!nonPoolable.ok) {
    assert.equal(nonPoolable.error, "capability_not_poolable");
    assert.deepEqual(nonPoolable.direct_hosts, ["h1"]);
  }
});

test("oracle: pool selection degrades when telemetry backend is down (2027-01-01 pool exec 502)", async () => {
  const store = new MemoryHostsStore(false);
  const now = "2027-01-01T07:51:00.000Z";
  await registerOrCheckinHost(store, { host_id: "h1", hostname: "h1", capabilities: ["shell"] }, now);
  await store.upsertPool({
    pool_id: "verify-temp",
    name: "Verify temp",
    description: "",
    enabled: true,
    required_capabilities: [],
    wanted_capabilities: [],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: false,
    max_session_age_sec: 3600,
    members: [{ host_id: "h1", drained: false, weight: 1, auto_enrolled: false, added_at: now }],
    created_at: now,
    updated_at: now,
  });
  const downTelemetry = {
    backend: "turso_hrana" as const,
    ingest: async () => {
      throw new Error("turso_telemetry_failed: HTTP 401");
    },
    latest: async () => {
      throw new Error("turso_telemetry_failed: HTTP 401");
    },
    history: async () => {
      throw new Error("turso_telemetry_failed: HTTP 401");
    },
    latestAll: async () => {
      throw new Error("turso_telemetry_failed: HTTP 401");
    },
  };
  const picked = await selectHostFromPool(store, downTelemetry, "verify-temp", { capability: "shell" });
  assert.equal(picked.ok, true);
  if (picked.ok) {
    assert.equal(picked.host.host_id, "h1");
    assert.equal(picked.candidates[0]?.cpu_util_pct, null);
  }
});

test("oracle: sticky sessions enforce staleness, host unavailability failover, and PID/pname/both watch invalidation", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const baseMs = Date.parse("2026-12-31T10:00:00.000Z");
  const baseIso = new Date(baseMs).toISOString();

  await registerOrCheckinHost(store, { host_id: "h1", hostname: "h1", capabilities: ["shell"] }, baseIso);
  await registerOrCheckinHost(store, { host_id: "h2", hostname: "h2", capabilities: ["shell"] }, baseIso);
  await store.upsertPool({
    pool_id: "p1",
    name: "P1",
    description: "",
    enabled: true,
    required_capabilities: ["shell"],
    wanted_capabilities: [],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: true,
    max_session_age_sec: 60,
    members: [
      { host_id: "h1", drained: false, weight: 1, auto_enrolled: false, added_at: baseIso },
      { host_id: "h2", drained: false, weight: 1, auto_enrolled: false, added_at: baseIso },
    ],
    created_at: baseIso,
    updated_at: baseIso,
  });

  const opened = await resolveHostSession(store, telemetry, {
    pool: "p1",
    capability: "shell",
    watch: { pid: 4242, pname: "opencode", mode: "both" },
    nowMs: baseMs,
  });
  assert.equal(opened.ok, true);
  if (!opened.ok) return;
  const sid = opened.session.session_id;
  const firstHost = opened.host.host_id;

  // 1. Stale session fails closed without override, succeeds with allow_stale_session.
  const stale = await resolveHostSession(store, telemetry, { session_id: sid, nowMs: baseMs + 120_000 });
  assert.equal(stale.ok, false);
  if (!stale.ok) assert.equal(stale.error, "session_too_old");
  const staleOverride = await resolveHostSession(store, telemetry, {
    session_id: sid,
    allow_stale_session: true,
    nowMs: baseMs + 120_000,
  });
  assert.equal(staleOverride.ok, true);

  // 2. PID reused with mismatched pname invalidates 'both' watch.
  await telemetry.ingest({
    host_id: firstHost,
    hostname: firstHost,
    captured_at: baseIso,
    watched_processes: [{ pid: 4242, pname: "opencode", alive: true, actual_pname: "nginx" }],
  });
  const watchFail = await resolveHostSession(store, telemetry, { session_id: sid, nowMs: baseMs + 5_000 });
  assert.equal(watchFail.ok, false);
  if (!watchFail.ok) assert.equal(watchFail.error, "session_watch_invalidated");

  const watchDirect = evaluateWatchAgainstTelemetry(4242, "opencode", "both", {
    host_id: firstHost,
    hostname: firstHost,
    captured_at: baseIso,
    watched_processes: [{ pid: 4242, pname: "opencode", alive: true, actual_pname: "opencode" }],
  });
  assert.equal(watchDirect.valid, true);

  // 3. Pinned host offline fails closed unless allow_new_host: true, recording failover event in history.
  const pinnedHost = await store.getHost(firstHost);
  assert.ok(pinnedHost);
  pinnedHost.status = "offline";
  await store.upsertHost(pinnedHost);

  const down = await resolveHostSession(store, telemetry, {
    session_id: sid,
    allow_invalidated_watch: true,
    nowMs: baseMs + 6_000,
  });
  assert.equal(down.ok, false);
  if (!down.ok) assert.equal(down.error, "session_host_unavailable");

  const failover = await resolveHostSession(store, telemetry, {
    session_id: sid,
    allow_new_host: true,
    allow_invalidated_watch: true,
    nowMs: baseMs + 7_000,
  });
  assert.equal(failover.ok, true);
  if (failover.ok) {
    assert.equal(failover.failed_over, true);
    assert.notEqual(failover.host.host_id, firstHost);
  }
  const events = await store.listSessionEvents(sid);
  assert.equal(
    events.some((e) => e.tool_name === "session.failover"),
    true,
  );
});

test("oracle: per-capability self-test and dispatch work across configured transports", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  await registerOrCheckinHost(store, {
    host_id: "box-1",
    hostname: "box-1",
    capabilities: ["shell", "desktop_commander"],
    transports: [{ id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://box-1.example.com" }],
  });
  const deps = makeDeps(store, telemetry);
  const mockFetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url.endsWith("/health")) return new Response("ok", { status: 200 });
    // laptop-agent POST /exec reply shape (#36394 oracle)
    return new Response(
      JSON.stringify({
        results: [{ stdout: "hello\n", stderr: "", exit: 0, timeout: false, truncated: false, error: null }],
      }),
      { status: 200 },
    );
  }) as typeof fetch;

  const selftest = await runCapabilitySelfTest(deps, "box-1", "shell", mockFetch);
  assert.ok(selftest);
  assert.equal(selftest.results[0]?.ok, true);
  assert.equal(selftest.results[0]?.transport_used, "cloudflare_tunnel");

  const execRes = await dispatchHostAction(deps, {
    host: "box-1",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: "echo hello" },
    fetchFn: mockFetch,
  });
  assert.equal(execRes.status, 200);
  assert.equal(execRes.body.ok, true);
  assert.equal(execRes.body.host_id, "box-1");
  assert.equal(execRes.body.transport_used, "cloudflare_tunnel");
  assert.equal((execRes.body.result as { stdout: string }).stdout, "hello\n");
  assert.equal((execRes.body.result as { exit: number }).exit, 0);
});

test("oracle: telemetry store selects Supabase, Turso, Neon, or ephemeral memory and never falls back to D1/R2", async () => {
  assert.equal(resolveHostTelemetryStore({}).backend, "ephemeral_memory");

  const seen: string[] = [];
  const fakeFetch = (async (input: RequestInfo | URL, _init?: RequestInit) => {
    seen.push(String(input));
    return new Response(
      JSON.stringify([{ host_id: "h1", snapshot: { host_id: "h1", hostname: "h1", captured_at: "t" } }]),
      {
        status: 200,
      },
    );
  }) as typeof fetch;

  const supa = new SupabasePostgrestTelemetryStore("https://proj.supabase.co", "svc", fakeFetch);
  await supa.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(seen[0]?.includes("/rest/v1/host_telemetry_latest"), true);
  assert.equal(seen[1]?.includes("/rest/v1/host_telemetry_samples"), true);

  const turso = new TursoHranaTelemetryStore(
    "libsql://db-org.turso.io",
    "tok",
    (async () =>
      new Response(JSON.stringify({ results: [{ type: "ok" }, { type: "ok" }] }), { status: 200 })) as typeof fetch,
  );
  await turso.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(turso.backend, "turso_hrana");

  const neon = new NeonHttpTelemetryStore(
    "https://neon.example/sql",
    "postgres://u:p@h/db",
    (async () => new Response(JSON.stringify({ rows: [] }), { status: 200 })) as typeof fetch,
  );
  await neon.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(neon.backend, "neon_http");
});

// ---------------------------------------------------------------------------
// P1-4: Host Client Auth & Auto-Hydration via PM_MANAGED_AUTHORITY
// ---------------------------------------------------------------------------

function makeMockAuthority(clients: Record<string, { secret: string; result: AuthenticateHostClientResult }>): {
  binding: PmManagedAuthorityBinding;
  calls: Array<{ clientId: unknown; secret: unknown }>;
} {
  const calls: Array<{ clientId: unknown; secret: unknown }> = [];
  const binding: PmManagedAuthorityBinding = {
    async authenticateHostClient(clientId: unknown, secret: unknown): Promise<AuthenticateHostClientResult> {
      calls.push({ clientId, secret });
      if (typeof clientId !== "string" || typeof secret !== "string") {
        return { ok: false, reason: "invalid_client" };
      }
      const rec = clients[clientId];
      if (!rec || rec.secret !== secret) {
        return { ok: false, reason: "invalid_client" };
      }
      return rec.result;
    },
  };
  return { binding, calls };
}

async function makeHostAuthDeps(authority?: PmManagedAuthorityBinding) {
  const h = await makeHarness();
  const hostsToken = "svc-token-for-hosts-door-0123456789abcdef";
  const config = configFromEnv({
    TENANCY_FIXTURE_JSON: JSON.stringify({
      service_tokens: [
        {
          sha256: await sha256Hex(hostsToken),
          binding_id: BINDING_A,
          routes: ["hosts"],
          active: true,
          label: "pm-hosts-door",
        },
        {
          sha256: await sha256Hex(QUEUE_SERVICE_TOKEN),
          binding_id: BINDING_A,
          routes: ["queue"],
          active: true,
          label: "queue-only",
        },
      ],
    }),
  });
  const hostsStore = new MemoryHostsStore(true);
  const hostTelemetryStore = new MemoryHostTelemetryStore();
  const deps: AuthDeps = {
    ...h.deps,
    config,
    hostsStore,
    hostTelemetryStore,
    ...(authority ? { pmManagedAuthority: authority } : {}),
  };
  return { deps, hostsStore, hostTelemetryStore, hostsToken };
}

test("oracle: P1-4 buildDeps wires PM_MANAGED_AUTHORITY into AuthDeps", () => {
  const mock = makeMockAuthority({});
  const depsWith = buildDeps({ PM_MANAGED_AUTHORITY: mock.binding });
  assert.equal(depsWith.pmManagedAuthority, mock.binding);
  const depsWithout = buildDeps({});
  assert.equal(depsWithout.pmManagedAuthority, undefined);
});

test("oracle: P1-4 all 3 credential carriers authenticate host-agent routes, reject mixed auth channels fail-closed, and never store or echo client_secret", async () => {
  const hostCfg: McpxClientHostConfig = {
    allowAsHost: true,
    expectedCapabilities: ["shell"],
    disallowExtraCapabilities: false,
    autoPools: [],
  };
  const secretWithColon = "sec:with:colons:123";
  const authority = makeMockAuthority({
    mcpx_hdr: { secret: "hdr-secret-val", result: { ok: true, client_id: "mcpx_hdr", host_config: hostCfg } },
    mcpx_basic: { secret: secretWithColon, result: { ok: true, client_id: "mcpx_basic", host_config: hostCfg } },
    mcpx_body: { secret: "body-secret-val", result: { ok: true, client_id: "mcpx_body", host_config: hostCfg } },
  });
  const { deps, hostsStore, hostTelemetryStore, hostsToken } = await makeHostAuthDeps(authority.binding);

  // 1. X-Fleet-Client-Id & X-Fleet-Client-Secret headers
  const hdrCheckin = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_hdr",
        "x-fleet-client-secret": "hdr-secret-val",
      },
      body: JSON.stringify({ hostname: "hdr-box", capabilities: ["shell"] }),
    }),
    deps,
  );
  assert.equal(hdrCheckin.status, 201);
  const hdrText = await hdrCheckin.text();
  assert.equal(hdrText.includes("hdr-secret-val"), false);
  const hdrJson = JSON.parse(hdrText) as { host: HostRecord };
  assert.equal(hdrJson.host.host_id, "hdr-box");
  assert.equal(hdrJson.host.client_id, "mcpx_hdr");

  const hdrDesired = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/hdr-box/desired-config", {
      method: "GET",
      headers: { "x-fleet-client-id": "mcpx_hdr", "x-fleet-client-secret": "hdr-secret-val" },
    }),
    deps,
  );
  assert.equal(hdrDesired.status, 200);
  const hdrTel = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/hdr-box/telemetry", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_hdr",
        "x-fleet-client-secret": "hdr-secret-val",
      },
      body: JSON.stringify({ cpu: { total_cores: 4, total_util_pct: 12 } }),
    }),
    deps,
  );
  assert.equal(hdrTel.status, 200);
  assert.equal((await hostTelemetryStore.latest("hdr-box"))?.cpu?.total_util_pct, 12);

  // 2. Authorization: Basic (including colons inside secret!)
  const basicVal = `Basic ${btoa(`mcpx_basic:${secretWithColon}`)}`;
  const basicCheckin = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: basicVal },
      body: JSON.stringify({ hostname: "basic-box", capabilities: ["shell"] }),
    }),
    deps,
  );
  assert.equal(basicCheckin.status, 201);
  const basicDesired = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/basic-box/desired-config", {
      method: "GET",
      headers: { authorization: basicVal },
    }),
    deps,
  );
  assert.equal(basicDesired.status, 200);
  const basicTel = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/basic-box/telemetry", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: basicVal },
      body: JSON.stringify({ cpu: { total_cores: 8, total_util_pct: 25 } }),
    }),
    deps,
  );
  assert.equal(basicTel.status, 200);

  // 3. Checkin body { client_id, client_secret } — secret MUST be stripped before storage/echo!
  const bodyCheckin = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        hostname: "body-box",
        client_id: "mcpx_body",
        client_secret: "body-secret-val",
        capabilities: ["shell"],
      }),
    }),
    deps,
  );
  assert.equal(bodyCheckin.status, 201);
  const bodyText = await bodyCheckin.text();
  assert.equal(bodyText.includes("body-secret-val"), false);
  assert.equal(bodyText.includes("client_secret"), false);
  const storedBodyHost = await hostsStore.getHost("body-box");
  assert.ok(storedBodyHost);
  assert.equal(JSON.stringify(storedBodyHost).includes("body-secret-val"), false);
  assert.equal(JSON.stringify(storedBodyHost).includes("client_secret"), false);

  // 4. Mixing multiple secret-bearing credential channels fails closed (401 ambiguous_auth)
  const mixedCheckin = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_hdr",
        "x-fleet-client-secret": "hdr-secret-val",
        authorization: basicVal,
      },
      body: JSON.stringify({
        hostname: "prio-box",
        client_id: "mcpx_body",
        client_secret: "body-secret-val",
        capabilities: ["shell"],
      }),
    }),
    deps,
  );
  assert.equal(mixedCheckin.status, 401);
  assert.equal(((await mixedCheckin.json()) as { error: string }).error, "ambiguous_auth");

  // 4b. Basic auth with body.client_id (WITHOUT client_secret) is unambiguous and succeeds
  const basicWithBodyId = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: basicVal },
      body: JSON.stringify({
        hostname: "basic-id-box",
        client_id: "mcpx_basic",
        capabilities: ["shell"],
      }),
    }),
    deps,
  );
  assert.equal(basicWithBodyId.status, 201);
  assert.equal(((await basicWithBodyId.json()) as { host: HostRecord }).host.client_id, "mcpx_basic");

  // 5. Standard Bearer hosts-door token still works seamlessly on all 3 routes (including with body.client_id without client_secret)
  const doorCheckin = await dispatch(
    bearerReq("/v1/hosts/door-box/checkin", hostsToken, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ hostname: "door-box", client_id: "door-assigned-client", capabilities: ["shell"] }),
    }),
    deps,
  );
  assert.equal(doorCheckin.status, 201);
  const doorDesired = await dispatch(bearerReq("/v1/hosts/door-box/desired-config", hostsToken), deps);
  assert.equal(doorDesired.status, 200);
});

test("oracle: P1-4 checkin authoritatively hydrates host_config policy and prevents weakening or pool spoofing", async () => {
  const now = "2026-12-31T10:00:00.000Z";
  const authority = makeMockAuthority({
    mcpx_strict: {
      secret: "strict-secret",
      result: {
        ok: true,
        client_id: "mcpx_strict",
        host_config: {
          allowAsHost: true,
          expectedCapabilities: ["shell", "builds"],
          disallowExtraCapabilities: true,
          autoPools: ["assigned-pool"],
        },
      },
    },
  });
  const { deps, hostsStore } = await makeHostAuthDeps(authority.binding);

  await hostsStore.upsertPool({
    pool_id: "assigned-pool",
    name: "Assigned",
    description: "",
    enabled: true,
    required_capabilities: ["shell"],
    wanted_capabilities: [],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: false,
    max_session_age_sec: 3600,
    members: [],
    created_at: now,
    updated_at: now,
  });
  await hostsStore.upsertPool({
    pool_id: "unassigned-private-pool",
    name: "Unassigned Private",
    description: "",
    enabled: true,
    required_capabilities: ["shell"],
    wanted_capabilities: [],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: false,
    max_session_age_sec: 3600,
    members: [],
    created_at: now,
    updated_at: now,
  });

  // Malicious body attempts to: spoof client_id, weaken disallow_extra_capabilities to false,
  // drop expected_capabilities, sneak "gpu" into expected_capabilities, and self-enroll into unassigned pool.
  const res = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_strict",
        "x-fleet-client-secret": "strict-secret",
      },
      body: JSON.stringify({
        hostname: "strict-node",
        client_id: "spoofed_other_client",
        capabilities: ["shell", "gpu"],
        expected_capabilities: ["shell", "gpu"],
        disallow_extra_capabilities: false,
        auto_pools: ["unassigned-private-pool"],
      }),
    }),
    deps,
  );
  assert.equal(res.status, 201);
  const data = (await res.json()) as {
    host: HostRecord;
    warnings: Array<{ code: string; capability?: string }>;
    enrolled_pools: string[];
  };
  assert.equal(data.host.client_id, "mcpx_strict");
  assert.equal(data.host.disallow_extra_capabilities, true);
  assert.deepEqual(data.host.expected_capabilities.sort(), ["builds", "shell"]);
  assert.equal(data.host.capabilities.gpu, undefined);
  assert.equal(
    data.warnings.some((w) => w.code === "missing_expected_capability" && w.capability === "builds"),
    true,
  );
  assert.equal(
    data.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "gpu"),
    true,
  );
  assert.deepEqual(data.enrolled_pools, ["assigned-pool"]);
  const unassigned = await hostsStore.getPool("unassigned-private-pool");
  assert.equal(unassigned?.members.length, 0);
});

test("oracle: P1-4 multi-container reuse with colliding hostname deduplicates distinct host_ids and never leaks client_secret", async () => {
  const authority = makeMockAuthority({
    mcpx_shared: {
      secret: "shared-container-secret",
      result: {
        ok: true,
        client_id: "mcpx_shared",
        host_config: {
          allowAsHost: true,
          expectedCapabilities: ["shell"],
          disallowExtraCapabilities: false,
          autoPools: [],
        },
      },
    },
  });
  const { deps } = await makeHostAuthDeps(authority.binding);

  const c1 = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        hostname: "web",
        instance_id: "ctr-1",
        client_id: "mcpx_shared",
        client_secret: "shared-container-secret",
        capabilities: ["shell"],
      }),
    }),
    deps,
  );
  assert.equal(c1.status, 201);
  const c1Body = (await c1.json()) as { host: HostRecord; deduplicated: boolean };
  assert.equal(c1Body.host.host_id, "web");
  assert.equal(c1Body.deduplicated, false);

  const c2 = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        hostname: "web",
        instance_id: "ctr-2",
        client_id: "mcpx_shared",
        client_secret: "shared-container-secret",
        capabilities: ["shell"],
      }),
    }),
    deps,
  );
  assert.equal(c2.status, 201);
  const c2Text = await c2.text();
  assert.equal(c2Text.includes("shared-container-secret"), false);
  const c2Body = JSON.parse(c2Text) as { host: HostRecord; deduplicated: boolean };
  assert.notEqual(c2Body.host.host_id, "web");
  assert.equal(c2Body.host.host_id.startsWith("web-"), true);
  assert.equal(c2Body.deduplicated, true);

  // Both containers can read their own desired-config with the shared credentials
  const basic = `Basic ${btoa("mcpx_shared:shared-container-secret")}`;
  const d1 = await dispatch(
    new Request(`https://fleet-hosted.test/v1/hosts/${c1Body.host.host_id}/desired-config`, {
      headers: { authorization: basic },
    }),
    deps,
  );
  const d2 = await dispatch(
    new Request(`https://fleet-hosted.test/v1/hosts/${c2Body.host.host_id}/desired-config`, {
      headers: { authorization: basic },
    }),
    deps,
  );
  assert.equal(d1.status, 200);
  assert.equal(d2.status, 200);
});

test("oracle: P1-4 host-agent auth fails closed on all negative cases and keeps non-agent routes strictly behind hosts door", async () => {
  const okCfg: McpxClientHostConfig = {
    allowAsHost: true,
    expectedCapabilities: [],
    disallowExtraCapabilities: false,
    autoPools: [],
  };
  const authority = makeMockAuthority({
    mcpx_alice: { secret: "alice-sec", result: { ok: true, client_id: "mcpx_alice", host_config: okCfg } },
    mcpx_bob: { secret: "bob-sec", result: { ok: true, client_id: "mcpx_bob", host_config: okCfg } },
    mcpx_denied: { secret: "denied-sec", result: { ok: false, reason: "host_not_allowed" } },
    mcpx_false_flag: {
      secret: "false-flag-sec",
      result: { ok: true, client_id: "mcpx_false_flag", host_config: { ...okCfg, allowAsHost: false } },
    },
    mcpx_unavail: { secret: "unavail-sec", result: { ok: false, reason: "unavailable" } },
  });

  // 1. Missing PM_MANAGED_AUTHORITY -> 503 pm_authority_unconfigured
  const unconfigured = await makeHostAuthDeps(undefined);
  const r503 = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_alice",
        "x-fleet-client-secret": "alice-sec",
      },
      body: JSON.stringify({ hostname: "a" }),
    }),
    unconfigured.deps,
  );
  assert.equal(r503.status, 503);
  assert.equal(((await r503.json()) as { error: string }).error, "pm_authority_unconfigured");

  const { deps } = await makeHostAuthDeps(authority.binding);

  // 2. Authority unavailable -> 503 pm_authority_unavailable
  const rUnavail = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_unavail",
        "x-fleet-client-secret": "unavail-sec",
      },
      body: JSON.stringify({ hostname: "a" }),
    }),
    deps,
  );
  assert.equal(rUnavail.status, 503);
  assert.equal(((await rUnavail.json()) as { error: string }).error, "pm_authority_unavailable");

  // 3. invalid_client -> 401
  const rBadSec = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_alice",
        "x-fleet-client-secret": "wrong",
      },
      body: JSON.stringify({ hostname: "a" }),
    }),
    deps,
  );
  assert.equal(rBadSec.status, 401);
  assert.equal(((await rBadSec.json()) as { error: string }).error, "invalid_client");

  // 4. host_not_allowed (reason or allowAsHost: false) -> 403
  for (const [cid, sec] of [
    ["mcpx_denied", "denied-sec"],
    ["mcpx_false_flag", "false-flag-sec"],
  ]) {
    const r = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-fleet-client-id": cid!,
          "x-fleet-client-secret": sec!,
        },
        body: JSON.stringify({ hostname: "a" }),
      }),
      deps,
    );
    assert.equal(r.status, 403);
    assert.equal(((await r.json()) as { error: string }).error, "host_not_allowed");
  }

  // 5. Partial X-Fleet-Client-Id without secret -> 401 invalid_client
  const rPartial = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json", "x-fleet-client-id": "mcpx_alice" },
      body: JSON.stringify({ hostname: "a" }),
    }),
    deps,
  );
  assert.equal(rPartial.status, 401);
  assert.equal(((await rPartial.json()) as { error: string }).error, "invalid_client");

  // 6. Malformed Basic headers -> 401 invalid_client
  for (const badBasic of [
    "Basic !!!",
    `Basic ${btoa("nocolon")}`,
    `Basic ${btoa(":onlysecret")}`,
    `Basic ${btoa("onlyid:")}`,
    "Basic",
  ]) {
    const r = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/amd-6/desired-config", {
        headers: { authorization: badBasic },
      }),
      deps,
    );
    assert.equal(r.status, 401, badBasic);
    assert.equal(((await r.json()) as { error: string }).error, "invalid_client", badBasic);
  }

  // 7. Body client_secret without client_id -> 401 invalid_client
  const rBodyNoId = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ hostname: "a", client_secret: "alice-sec" }),
    }),
    deps,
  );
  assert.equal(rBodyNoId.status, 401);
  assert.equal(((await rBodyNoId.json()) as { error: string }).error, "invalid_client");

  // 8. Missing auth on all 3 endpoints -> 401 missing_token (even on empty POST body!)
  for (const req of [
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", { method: "POST" }),
    new Request("https://fleet-hosted.test/v1/hosts/amd-6/desired-config", { method: "GET" }),
    new Request("https://fleet-hosted.test/v1/hosts/amd-6/telemetry", { method: "POST" }),
  ]) {
    const r = await dispatch(req, deps);
    assert.equal(r.status, 401, req.url);
    assert.equal(((await r.json()) as { error: string }).error, "missing_token", req.url);
  }

  // 9. Wrong-door Bearer token (queue-only) -> 403 service_token_route_scope
  const rWrongDoor = await dispatch(bearerReq("/v1/hosts/amd-6/desired-config", QUEUE_SERVICE_TOKEN), deps);
  assert.equal(rWrongDoor.status, 403);
  assert.equal(((await rWrongDoor.json()) as { error: string }).error, "service_token_route_scope");

  // 10. Cross-host isolation: alice registers alice-box; bob cannot checkin/desired-config/telemetry it or door-owned amd-6
  const regAlice = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/alice-box/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_alice",
        "x-fleet-client-secret": "alice-sec",
      },
      body: JSON.stringify({ hostname: "alice-box", capabilities: ["shell"] }),
    }),
    deps,
  );
  assert.equal(regAlice.status, 201);

  for (const req of [
    new Request("https://fleet-hosted.test/v1/hosts/alice-box/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_bob",
        "x-fleet-client-secret": "bob-sec",
      },
      body: JSON.stringify({ hostname: "alice-box" }),
    }),
    new Request("https://fleet-hosted.test/v1/hosts/amd-6/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_bob",
        "x-fleet-client-secret": "bob-sec",
      },
      body: JSON.stringify({ hostname: "amd-6" }),
    }),
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_bob",
        "x-fleet-client-secret": "bob-sec",
      },
      body: JSON.stringify({ host_id: "alice-box", hostname: "alice-box" }),
    }),
    new Request("https://fleet-hosted.test/v1/hosts/alice-box/desired-config", {
      method: "GET",
      headers: { "x-fleet-client-id": "mcpx_bob", "x-fleet-client-secret": "bob-sec" },
    }),
    new Request("https://fleet-hosted.test/v1/hosts/alice-box/telemetry", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_bob",
        "x-fleet-client-secret": "bob-sec",
      },
      body: JSON.stringify({ cpu: { total_cores: 2, total_util_pct: 99 } }),
    }),
  ]) {
    const r = await dispatch(req, deps);
    assert.equal(r.status, 403, req.url);
    assert.equal(((await r.json()) as { error: string }).error, "host_client_mismatch", req.url);
  }

  // 11. Host client credentials MUST NOT authorize other /v1/hosts* or /v1/pools* routes
  for (const path of ["/v1/hosts", "/v1/pools"]) {
    const r = await dispatch(
      new Request(`https://fleet-hosted.test${path}`, {
        headers: { "x-fleet-client-id": "mcpx_alice", "x-fleet-client-secret": "alice-sec" },
      }),
      deps,
    );
    assert.equal(r.status, 401, path);
  }
});

// ---------------------------------------------------------------------------
// P1-6: Real tailscale_relay & ssh_relay Probes & Execution
// ---------------------------------------------------------------------------

test("oracle: #36394 probeTransport over cloudflare_tunnel relay GETs /health on the hop with auth headers and fails honestly on HTTP 502", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const secrets = new FixtureSecretsStore();
  await secrets.put("relay.access.id", "cf-id-val");
  await secrets.put("relay.access.sec", "cf-sec-val");
  await secrets.put("relay.bearer", "relay-bearer-val");

  await registerOrCheckinHost(store, {
    host_id: "bastion-cf",
    hostname: "bastion-cf",
    status: "online",
    capabilities: ["relay"],
    purposes: { relay: true },
    transports: [
      {
        id: "cf-bastion",
        kind: "cloudflare_tunnel",
        enabled: true,
        priority: 1,
        url: "https://bastion.example.com",
        access_client_id_secret: "relay.access.id",
        access_client_secret_secret: "relay.access.sec",
        bearer_secret: "relay.bearer",
      },
    ],
  });
  await registerOrCheckinHost(store, {
    host_id: "edge-ts",
    hostname: "edge-ts",
    status: "online",
    capabilities: ["shell"],
    transports: [
      {
        id: "ts-via-bastion",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "bastion-cf",
        target_address: "100.64.0.10",
        port: 4799,
      },
    ],
  });

  const deps: AuthDeps = {
    config: configFromEnv({}),
    hostsStore: store,
    hostTelemetryStore: telemetry,
    secretsStore: secrets,
  };
  const calls: Array<{ url: string; headers: Record<string, string>; body: Record<string, unknown> }> = [];
  let responseMode: "ok" | "body_false" | "http_502" = "ok";

  const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const hdrs: Record<string, string> = {};
    new Headers(init?.headers).forEach((v, k) => {
      hdrs[k.toLowerCase()] = v;
    });
    calls.push({
      url: String(input),
      headers: hdrs,
      body: JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>,
    });
    if (responseMode === "http_502") {
      return new Response(JSON.stringify({ ok: false, error: "bad_gateway" }), { status: 502 });
    }
    if (responseMode === "body_false") {
      return new Response(JSON.stringify({ ok: false, detail: "tailscale ping timeout" }), { status: 200 });
    }
    return new Response(JSON.stringify({ ok: true, detail: "pong 4ms" }), { status: 200 });
  }) as typeof fetch;

  const okRes = await runCapabilitySelfTest(deps, "edge-ts", "shell", mockFetch);
  assert.ok(okRes);
  assert.equal(okRes.results[0]?.ok, true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.url, "https://bastion.example.com/health");
  assert.equal(calls[0]?.headers["cf-access-client-id"], "cf-id-val");
  assert.equal(calls[0]?.headers["cf-access-client-secret"], "cf-sec-val");
  // laptop-agent auth is X-Agent-Token, not Authorization Bearer (#36394)
  assert.equal(calls[0]?.headers["x-agent-token"], "relay-bearer-val");
  assert.equal(calls[0]?.headers["authorization"], undefined);
  assert.equal(okRes.results[0]?.detail.includes("target leg not probed"), true);

  responseMode = "http_502";
  const http502Res = await runCapabilitySelfTest(deps, "edge-ts", "shell", mockFetch);
  assert.equal(http502Res?.results[0]?.ok, false);
});

test("oracle: P1-6 probeTransport over desktop_commander relay runs bounded tailscale/ssh probes with auth headers and rejects JSON-RPC errors", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const secrets = new FixtureSecretsStore();
  await secrets.put("dc.cf.id", "dc-cf-id");
  await secrets.put("dc.cf.sec", "dc-cf-sec");
  await secrets.put("dc.bearer", "dc-bearer-tok");

  await registerOrCheckinHost(store, {
    host_id: "bastion-dc",
    hostname: "bastion-dc",
    status: "online",
    capabilities: ["desktop_commander", "relay"],
    purposes: { relay: true },
    transports: [
      {
        id: "dc-bastion",
        kind: "desktop_commander",
        enabled: true,
        priority: 1,
        url: "https://dc-bastion.example.com/mcp",
        access_client_id_secret: "dc.cf.id",
        access_client_secret_secret: "dc.cf.sec",
        bearer_secret: "dc.bearer",
      },
    ],
  });
  const tsHost = (
    await registerOrCheckinHost(store, {
      host_id: "node-ts",
      hostname: "node-ts",
      status: "online",
      capabilities: ["shell"],
      transports: [
        {
          id: "ts-1",
          kind: "tailscale_relay",
          enabled: true,
          priority: 1,
          relay_host_id: "bastion-dc",
          target_address: "100.64.1.20",
          port: 4799,
        },
      ],
    })
  ).host;
  const sshHost = (
    await registerOrCheckinHost(store, {
      host_id: "node-ssh",
      hostname: "node-ssh",
      status: "online",
      capabilities: ["shell"],
      transports: [
        {
          id: "ssh-1",
          kind: "ssh_relay",
          enabled: true,
          priority: 1,
          relay_host_id: "bastion-dc",
          ssh_user: "ops",
          ssh_host: "node-ssh.internal",
          ssh_port: 2222,
        },
      ],
    })
  ).host;

  const deps: AuthDeps = {
    config: configFromEnv({}),
    hostsStore: store,
    hostTelemetryStore: telemetry,
    secretsStore: secrets,
  };
  const commands: string[] = [];
  let mode: "ok" | "rpc_error" | "is_error" = "ok";

  const mockFetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
    const hdrs = new Headers(init?.headers);
    assert.equal(hdrs.get("cf-access-client-id"), "dc-cf-id");
    assert.equal(hdrs.get("cf-access-client-secret"), "dc-cf-sec");
    assert.equal(hdrs.get("authorization"), "Bearer dc-bearer-tok");
    const body = JSON.parse(String(init?.body ?? "{}")) as {
      method: string;
      params: { name: string; arguments: { command: string } };
    };
    assert.equal(body.method, "tools/call");
    assert.equal(body.params.name, "start_process");
    commands.push(body.params.arguments.command);
    if (mode === "rpc_error") {
      return new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, error: { code: -32000, message: "exec denied" } }), {
        status: 200,
      });
    }
    if (mode === "is_error") {
      return new Response(
        JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          result: { isError: true, content: [{ type: "text", text: "host unreachable" }] },
        }),
        { status: 200 },
      );
    }
    return new Response(
      JSON.stringify({ jsonrpc: "2.0", id: 1, result: { content: [{ type: "text", text: "pong" }] } }),
      { status: 200 },
    );
  }) as typeof fetch;

  const tsProbe = await probeTransport(tsHost.transports[0]!, deps, mockFetch, 6000, tsHost, new Set([tsHost.host_id]));
  assert.equal(tsProbe.ok, true);
  assert.equal(commands[0], "tailscale ping -c 1 --timeout=5s 100.64.1.20");

  const sshProbe = await probeTransport(
    sshHost.transports[0]!,
    deps,
    mockFetch,
    6000,
    sshHost,
    new Set([sshHost.host_id]),
  );
  assert.equal(sshProbe.ok, true);
  assert.equal(
    commands[1],
    "ssh -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=accept-new -p 2222 ops@node-ssh.internal true",
  );

  mode = "rpc_error";
  const err1 = await probeTransport(tsHost.transports[0]!, deps, mockFetch, 6000, tsHost, new Set([tsHost.host_id]));
  assert.equal(err1.ok, false);
  assert.equal(err1.detail.includes("exec denied"), true);

  mode = "is_error";
  const err2 = await probeTransport(sshHost.transports[0]!, deps, mockFetch, 6000, sshHost, new Set([sshHost.host_id]));
  assert.equal(err2.ok, false);
  assert.equal(err2.detail.includes("host unreachable"), true);
});

test("oracle: #36394 dispatchHostAction speaks laptop-agent /exec, fails honestly where no endpoint exists, base64-safe relay encoding", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const secrets = new FixtureSecretsStore();
  await secrets.put("cf.id", "cf-id-1");
  await secrets.put("cf.sec", "cf-sec-1");
  await secrets.put("cf.tok", "cf-tok-1");
  await secrets.put("dc.id", "dc-id-1");
  await secrets.put("dc.sec", "dc-sec-1");
  await secrets.put("dc.tok", "dc-tok-1");

  await registerOrCheckinHost(store, {
    host_id: "relay-cf",
    hostname: "relay-cf",
    status: "online",
    capabilities: ["relay"],
    purposes: { relay: true },
    transports: [
      {
        id: "t-cf",
        kind: "cloudflare_tunnel",
        enabled: true,
        priority: 1,
        url: "https://relay-cf.example.com",
        access_client_id_secret: "cf.id",
        access_client_secret_secret: "cf.sec",
        bearer_secret: "cf.tok",
      },
    ],
  });
  await registerOrCheckinHost(store, {
    host_id: "relay-dc",
    hostname: "relay-dc",
    status: "online",
    capabilities: ["desktop_commander", "relay"],
    purposes: { relay: true, desktop_commander: true },
    transports: [
      {
        id: "t-dc",
        kind: "desktop_commander",
        enabled: true,
        priority: 1,
        url: "https://relay-dc.example.com/mcp",
        access_client_id_secret: "dc.id",
        access_client_secret_secret: "dc.sec",
        bearer_secret: "dc.tok",
      },
    ],
  });
  await registerOrCheckinHost(store, {
    host_id: "target-cf-relay",
    hostname: "target-cf-relay",
    status: "online",
    capabilities: ["shell"],
    transports: [
      {
        id: "ts-via-cf",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "relay-cf",
        target_address: "100.64.2.1",
        port: 4799,
      },
    ],
  });
  await registerOrCheckinHost(store, {
    host_id: "target-dc-ts",
    hostname: "target-dc-ts",
    status: "online",
    capabilities: ["shell"],
    transports: [
      {
        id: "ts-via-dc",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "relay-dc",
        target_address: "100.64.2.2",
        port: 4799,
      },
    ],
  });
  await registerOrCheckinHost(store, {
    host_id: "target-dc-ssh",
    hostname: "target-dc-ssh",
    status: "online",
    capabilities: ["shell"],
    transports: [
      {
        id: "ssh-via-dc",
        kind: "ssh_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "relay-dc",
        ssh_user: "deploy",
        ssh_host: "target-ssh.internal",
        ssh_port: 22,
      },
    ],
  });

  const deps: AuthDeps = {
    config: configFromEnv({}),
    hostsStore: store,
    hostTelemetryStore: telemetry,
    secretsStore: secrets,
  };
  const recorded: Array<{ url: string; headers: Headers; body: Record<string, unknown> }> = [];
  const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
    recorded.push({ url: String(input), headers: new Headers(init?.headers), body });
    // Emulate supergateway stateful streamable HTTP: initialize mints a
    // session id, notifications/initialized is 202, tools/call requires
    // the session header (bare call is 400 live).
    if (body.method === "initialize") {
      return new Response(JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { protocolVersion: "2025-03-26" } }), {
        status: 200,
        headers: { "mcp-session-id": "sess-test-1" },
      });
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/call" && new Headers(init?.headers).get("mcp-session-id") !== "sess-test-1") {
      return new Response(
        JSON.stringify({
          jsonrpc: "2.0",
          error: { code: -32000, message: "Bad Request: No valid session ID provided" },
          id: null,
        }),
        { status: 400 },
      );
    }
    return new Response(JSON.stringify({ jsonrpc: "2.0", id: body.id, ok: true, result: { ok: true } }), {
      status: 200,
    });
  }) as typeof fetch;
  const toolCalls = () => recorded.filter((r) => r.body.method === "tools/call");

  // 1. Direct desktop_commander dispatch also attaches CF-Access headers (regression fix)
  const directDc = await dispatchHostAction(deps, {
    host: "relay-dc",
    capability: "desktop_commander",
    purpose: "desktop_commander",
    tool_name: "host.commander.call",
    transport_kind: "desktop_commander",
    payload: { tool: "start_process", arguments: { command: "echo hi" } },
    fetchFn: mockFetch,
  });
  assert.equal(directDc.status, 200);
  assert.equal(recorded[0]?.headers.get("cf-access-client-id"), "dc-id-1");
  assert.equal(recorded[0]?.headers.get("cf-access-client-secret"), "dc-sec-1");
  assert.equal(recorded[0]?.headers.get("authorization"), "Bearer dc-tok-1");

  // 2. cloudflare_tunnel relay to a DIFFERENT host: laptop-agent has no
  // relay endpoint, so exec/configure fail honestly with zero fetch calls
  // rather than running on the relay host (#36394).
  const beforeRelay = recorded.length;
  const cfExec = await dispatchHostAction(deps, {
    host: "target-cf-relay",
    action: "exec",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: "uname -a" },
    fetchFn: mockFetch,
  });
  assert.equal(cfExec.status, 502);
  assert.equal(cfExec.body.error, "relay_exec_unsupported");
  assert.equal(recorded.length, beforeRelay);

  const cfCfg = await dispatchHostAction(deps, {
    host: "target-cf-relay",
    action: "configure",
    tool_name: "host.configure",
    payload: { endpoint_path: "/v1/configure", config_patch: { enabled: true }, repair: true },
    fetchFn: mockFetch,
  });
  assert.equal(cfCfg.status, 502);
  assert.equal(cfCfg.body.error, "configure_unsupported_on_laptop_agent");
  assert.equal(recorded.length, beforeRelay);

  // 3. desktop_commander tailscale_relay exec & configure with shell-metachar payload (must be safely base64-encoded!)
  const nastyCommand = "echo 'hello'; $(whoami) && rm -rf /tmp/never`id`";
  const dcTsExec = await dispatchHostAction(deps, {
    host: "target-dc-ts",
    action: "exec",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: nastyCommand },
    fetchFn: mockFetch,
  });
  assert.equal(dcTsExec.status, 200);
  const tsCmd = (toolCalls()[1]?.body.params as { arguments: { command: string } }).arguments.command;
  assert.equal(tsCmd.includes(nastyCommand), false);
  assert.equal(tsCmd.includes("http://100.64.2.2:4799/exec"), true);
  const b64Match = /^printf '%s' '([A-Za-z0-9+/=]+)' \| base64 -d \| /.exec(tsCmd);
  assert.ok(b64Match);
  const decodedPayload = JSON.parse(Buffer.from(b64Match[1]!, "base64").toString("utf8")) as {
    cmds: Array<{ shell: string }>;
    timeout_s: number;
  };
  assert.equal(decodedPayload.cmds[0]?.shell, nastyCommand);
  assert.equal(typeof decodedPayload.timeout_s, "number");

  // 4. desktop_commander ssh_relay exec: command base64'd into bash -s on
  // the target (no relay-apply verb exists, #36394); configure is honest.
  const dcSshExec = await dispatchHostAction(deps, {
    host: "target-dc-ssh",
    action: "exec",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: nastyCommand },
    fetchFn: mockFetch,
  });
  assert.equal(dcSshExec.status, 200);
  const sshCmd = (toolCalls()[2]?.body.params as { arguments: { command: string } }).arguments.command;
  assert.equal(sshCmd.includes(nastyCommand), false);
  assert.equal(
    sshCmd.includes(
      "ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new -p 22 deploy@target-ssh.internal bash -s",
    ),
    true,
  );
  const sshB64 = /^printf '%s' '([A-Za-z0-9+/=]+)' \| base64 -d \| /.exec(sshCmd);
  assert.ok(sshB64);
  assert.equal(Buffer.from(sshB64[1]!, "base64").toString("utf8"), nastyCommand);
  assert.equal(toolCalls()[2]?.headers.get("cf-access-client-id"), "dc-id-1");
});

test("oracle: P1-6 relay probes and dispatch fail closed with zero fetch calls on offline/disabled/non-relay hop, cycles (A->A, A->B->A), and injection inputs", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  let fetchCalled = 0;
  const neverFetch = (async () => {
    fetchCalled++;
    throw new Error("network must not be called on fail-closed relay guard");
  }) as typeof fetch;

  await registerOrCheckinHost(store, {
    host_id: "relay-offline",
    hostname: "relay-offline",
    status: "offline",
    purposes: { relay: true },
    transports: [{ id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://off.example" }],
  });
  const disabledHost = (
    await registerOrCheckinHost(store, {
      host_id: "relay-disabled",
      hostname: "relay-disabled",
      status: "online",
      purposes: { relay: true },
      transports: [{ id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://dis.example" }],
    })
  ).host;
  disabledHost.enabled = false;
  await store.upsertHost(disabledHost);

  await registerOrCheckinHost(store, {
    host_id: "relay-no-purpose",
    hostname: "relay-no-purpose",
    status: "online",
    purposes: { relay: false },
    transports: [{ id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://np.example" }],
  });
  await registerOrCheckinHost(store, {
    host_id: "relay-valid",
    hostname: "relay-valid",
    status: "online",
    purposes: { relay: true },
    transports: [{ id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://ok.example" }],
  });

  // 2-hop cycle hosts: cyc-a -> cyc-b -> cyc-a
  const cycA = (
    await registerOrCheckinHost(store, {
      host_id: "cyc-a",
      hostname: "cyc-a",
      status: "online",
      capabilities: ["shell"],
      purposes: { relay: true },
      transports: [
        {
          id: "r1",
          kind: "tailscale_relay",
          enabled: true,
          priority: 1,
          relay_host_id: "cyc-b",
          target_address: "100.64.9.1",
        },
      ],
    })
  ).host;
  await registerOrCheckinHost(store, {
    host_id: "cyc-b",
    hostname: "cyc-b",
    status: "online",
    capabilities: ["shell"],
    purposes: { relay: true },
    transports: [
      {
        id: "r2",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "cyc-a",
        target_address: "100.64.9.2",
      },
    ],
  });

  const deps = makeDeps(store, telemetry);
  const cases: Array<{ label: string; host: HostRecord; expectSubstr: string }> = [
    {
      label: "missing relay host",
      host: {
        ...cycA,
        host_id: "t-missing",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "does-not-exist",
            target_address: "100.64.0.1",
          },
        ],
      },
      expectSubstr: "not found",
    },
    {
      label: "disabled relay host",
      host: {
        ...cycA,
        host_id: "t-disabled",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-disabled",
            target_address: "100.64.0.1",
          },
        ],
      },
      expectSubstr: "disabled",
    },
    {
      label: "offline relay host",
      host: {
        ...cycA,
        host_id: "t-offline",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-offline",
            target_address: "100.64.0.1",
          },
        ],
      },
      expectSubstr: "offline",
    },
    {
      label: "relay purpose disabled",
      host: {
        ...cycA,
        host_id: "t-nopurp",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-no-purpose",
            target_address: "100.64.0.1",
          },
        ],
      },
      expectSubstr: "relay purpose disabled",
    },
    {
      label: "self-cycle A -> A",
      host: {
        ...cycA,
        host_id: "cyc-self",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "cyc-self",
            target_address: "100.64.0.1",
          },
        ],
      },
      expectSubstr: "cycle",
    },
    {
      label: "2-hop cycle A -> B -> A",
      host: cycA,
      expectSubstr: "cycle",
    },
    {
      label: "shell injection in target_address",
      host: {
        ...cycA,
        host_id: "t-inj-1",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            target_address: "100.64.0.1; id",
          },
        ],
      },
      expectSubstr: "unsafe target_address",
    },
    {
      label: "leading dash option injection in target_address",
      host: {
        ...cycA,
        host_id: "t-inj-2",
        transports: [
          {
            id: "x",
            kind: "ssh_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            ssh_user: "ops",
            ssh_host: "-oProxyCommand=id",
          },
        ],
      },
      expectSubstr: "unsafe ssh_host",
    },
    {
      label: "invalid ssh_user",
      host: {
        ...cycA,
        host_id: "t-inj-3",
        transports: [
          {
            id: "x",
            kind: "ssh_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            ssh_user: "root;id",
            ssh_host: "box.internal",
          },
        ],
      },
      expectSubstr: "unsafe ssh_user",
    },
    {
      label: "port 0",
      host: {
        ...cycA,
        host_id: "t-port-0",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            target_address: "100.64.0.1",
            port: 0,
          },
        ],
      },
      expectSubstr: "invalid port",
    },
    {
      label: "port 70000",
      host: {
        ...cycA,
        host_id: "t-port-hi",
        transports: [
          {
            id: "x",
            kind: "ssh_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            ssh_user: "ops",
            ssh_host: "box.internal",
            ssh_port: 70000,
          },
        ],
      },
      expectSubstr: "invalid port",
    },
    {
      label: "port NaN",
      host: {
        ...cycA,
        host_id: "t-port-nan",
        transports: [
          {
            id: "x",
            kind: "tailscale_relay",
            enabled: true,
            priority: 1,
            relay_host_id: "relay-valid",
            target_address: "100.64.0.1",
            port: Number.NaN,
          },
        ],
      },
      expectSubstr: "invalid port",
    },
  ];

  // Register self-cycle host so findHostByName resolves it to verify cycle check specifically
  await store.upsertHost(cases.find((c) => c.label === "self-cycle A -> A")!.host);

  for (const tc of cases) {
    const res = await probeTransport(
      tc.host.transports[0]!,
      deps,
      neverFetch,
      6000,
      tc.host,
      new Set([tc.host.host_id]),
    );
    assert.equal(res.ok, false, tc.label);
    assert.equal(res.detail.toLowerCase().includes(tc.expectSubstr), true, `${tc.label}: got '${res.detail}'`);
  }

  // Also verify dispatchHostAction fails closed on 2-hop cycle without calling fetch
  const dispCyc = await dispatchHostAction(deps, {
    host: "cyc-a",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: "id" },
    fetchFn: neverFetch,
  });
  assert.equal(dispCyc.status, 502);
  assert.equal(dispCyc.body.ok, false);
  assert.equal(dispCyc.body.error, "relay_cycle_detected");
  assert.equal(fetchCalled, 0);
});

// ---------------------------------------------------------------------------
// P2-2: Persisted Pool rr_cursor & crypto.getRandomValues Tie-Breaking
// ---------------------------------------------------------------------------

test(
  "oracle: P2-2 D1HostsStore persists pool rr_cursor in SQLite across isolate restarts and rotates through least-busy band",
  withRestartableDb(async (restart) => {
    const now = "2026-12-31T10:00:00.000Z";
    const telemetry = new MemoryHostTelemetryStore();

    // Isolate 1: seed 2 hosts in least-busy band (score 10.0 vs score 12.2, delta 2.2 <= LEAST_BUSY_BAND 5.0)
    const store1 = new D1HostsStore(restart());
    await registerOrCheckinHost(store1, { host_id: "node-a", hostname: "node-a", capabilities: ["shell"] }, now);
    await registerOrCheckinHost(store1, { host_id: "node-b", hostname: "node-b", capabilities: ["shell"] }, now);
    await store1.upsertPool({
      pool_id: "rr-pool",
      name: "RR Pool",
      description: "",
      enabled: true,
      required_capabilities: ["shell"],
      wanted_capabilities: [],
      excluded_capabilities: [],
      selection_strategy: "least_busy_rr",
      auto_enroll: false,
      max_session_age_sec: 3600,
      members: [
        { host_id: "node-a", drained: false, weight: 1, auto_enrolled: false, added_at: now },
        { host_id: "node-b", drained: false, weight: 1, auto_enrolled: false, added_at: now },
      ],
      created_at: now,
      updated_at: now,
    });

    // node-a score = 10*0.55 + 18*0.25 = 10.0; node-b score = 14*0.55 + 18*0.25 = 12.2 (both inside band <= 15.0)
    await telemetry.ingest({
      host_id: "node-a",
      hostname: "node-a",
      captured_at: now,
      cpu: { total_cores: 8, total_util_pct: 10 },
      ram: { total_bytes: 100, used_bytes: 18, free_bytes: 82, used_pct: 18 },
    });
    await telemetry.ingest({
      host_id: "node-b",
      hostname: "node-b",
      captured_at: now,
      cpu: { total_cores: 8, total_util_pct: 14 },
      ram: { total_bytes: 100, used_bytes: 18, free_bytes: 82, used_pct: 18 },
    });

    const pick1 = await selectHostFromPool(store1, telemetry, "rr-pool", { capability: "shell" });
    assert.equal(pick1.ok, true);
    if (!pick1.ok) return;
    assert.equal(pick1.rr_cursor, 0);
    assert.equal(pick1.host.host_id, "node-a");

    // Simulate full Worker isolate restart: brand-new SQLite handle + brand-new D1HostsStore instance!
    const store2 = new D1HostsStore(restart());
    const poolAfter1 = await store2.getPool("rr-pool");
    assert.equal(poolAfter1?.rr_cursor, 1);

    const pick2 = await selectHostFromPool(store2, telemetry, "rr-pool", { capability: "shell" });
    assert.equal(pick2.ok, true);
    if (!pick2.ok) return;
    assert.equal(pick2.rr_cursor, 1);
    assert.equal(pick2.host.host_id, "node-b");

    // Preview (advanceCursor: false) reads persisted cursor (2) without advancing it!
    const preview = await selectHostFromPool(store2, telemetry, "rr-pool", {
      capability: "shell",
      advanceCursor: false,
    });
    assert.equal(preview.ok, true);
    if (!preview.ok) return;
    assert.equal(preview.rr_cursor, 2);
    assert.equal(preview.host.host_id, "node-a");

    // Simulate another Worker isolate restart: cursor must STILL be 2 (not reset to 0 and not advanced by preview!)
    const store3 = new D1HostsStore(restart());
    const pick3 = await selectHostFromPool(store3, telemetry, "rr-pool", { capability: "shell" });
    assert.equal(pick3.ok, true);
    if (!pick3.ok) return;
    assert.equal(pick3.rr_cursor, 2);
    assert.equal(pick3.host.host_id, "node-a");

    const pick4 = await selectHostFromPool(store3, telemetry, "rr-pool", { capability: "shell" });
    assert.equal(pick4.ok, true);
    if (!pick4.ok) return;
    assert.equal(pick4.rr_cursor, 3);
    assert.equal(pick4.host.host_id, "node-b");
  }),
);

test("oracle: P2-2 equal-score tie-breaking supports deterministic randomFn control and real crypto.getRandomValues distribution", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  const now = "2026-12-31T10:00:00.000Z";

  await registerOrCheckinHost(store, { host_id: "alpha", hostname: "alpha", capabilities: ["shell"] }, now);
  await registerOrCheckinHost(store, { host_id: "zeta", hostname: "zeta", capabilities: ["shell"] }, now);
  await store.upsertPool({
    pool_id: "tie-pool",
    name: "Tie Pool",
    description: "",
    enabled: true,
    required_capabilities: ["shell"],
    wanted_capabilities: [],
    excluded_capabilities: [],
    selection_strategy: "least_busy_rr",
    auto_enroll: false,
    max_session_age_sec: 3600,
    members: [
      { host_id: "alpha", drained: false, weight: 1, auto_enrolled: false, added_at: now },
      { host_id: "zeta", drained: false, weight: 1, auto_enrolled: false, added_at: now },
    ],
    created_at: now,
    updated_at: now,
  });

  // Identical telemetry => identical score (20.0 vs 20.0)
  for (const id of ["alpha", "zeta"]) {
    await telemetry.ingest({
      host_id: id,
      hostname: id,
      captured_at: now,
      cpu: { total_cores: 8, total_util_pct: 25 },
      ram: { total_bytes: 100, used_bytes: 25, free_bytes: 75, used_pct: 25 },
    });
  }

  // Deterministic tie-break verification via injected randomFn (cursor fixed at 0)
  const detSwap = await selectHostFromPool(store, telemetry, "tie-pool", {
    capability: "shell",
    advanceCursor: false,
    randomFn: () => 0.0,
  });
  const detKeep = await selectHostFromPool(store, telemetry, "tie-pool", {
    capability: "shell",
    advanceCursor: false,
    randomFn: () => 0.99,
  });
  assert.equal(detSwap.ok, true);
  assert.equal(detKeep.ok, true);
  if (detSwap.ok && detKeep.ok) {
    assert.equal(detSwap.host.host_id, "zeta");
    assert.equal(detKeep.host.host_id, "alpha");
  }

  // Statistical non-alphabetical distribution using real crypto.getRandomValues over 40 trials
  const counts = new Map<string, number>();
  for (let i = 0; i < 40; i++) {
    const res = await selectHostFromPool(store, telemetry, "tie-pool", {
      capability: "shell",
      advanceCursor: false,
    });
    assert.equal(res.ok, true);
    if (res.ok) {
      counts.set(res.host.host_id, (counts.get(res.host.host_id) ?? 0) + 1);
    }
  }
  assert.ok(
    (counts.get("alpha") ?? 0) > 0,
    `expected 'alpha' to be picked at least once in 40 trials, got ${JSON.stringify([...counts])}`,
  );
  assert.ok(
    (counts.get("zeta") ?? 0) > 0,
    `expected 'zeta' to be picked at least once in 40 trials, got ${JSON.stringify([...counts])}`,
  );
});

// ---------------------------------------------------------------------------
// Rework Security & DoS Regression Tests (BLOCKING-1..4 & Hardenings)
// ---------------------------------------------------------------------------

test(
  "oracle: BLOCKING-1 host_client checkin against real D1HostsStore cannot shadow amd-6 by hostname and strips all *_secret transport bindings",
  withRestartableDb(async (restart) => {
    const d1Store = new D1HostsStore(restart());
    const secrets = new FixtureSecretsStore();
    await secrets.put("laptop-agent-token", "SUPER_SECRET_LAPTOP_TOKEN_999");
    await secrets.put("cf.id", "SUPER_SECRET_CF_ID");
    await secrets.put("cf.sec", "SUPER_SECRET_CF_SEC");

    const authority = makeMockAuthority({
      "client-A": {
        secret: "sec-A",
        result: {
          ok: true,
          client_id: "client-A",
          host_config: {
            allowAsHost: true,
            expectedCapabilities: ["shell"],
            disallowExtraCapabilities: false,
            autoPools: [],
          },
        },
      },
    });
    const base = await makeHostAuthDeps(authority.binding);
    const deps: AuthDeps = {
      ...base.deps,
      hostsStore: d1Store,
      secretsStore: secrets,
    };

    const before = await d1Store.findHostByName("amd");
    assert.equal(before?.host_id, "amd-6");
    assert.equal(before?.client_id, null);

    // 1. Auto-checkin with hostname="amd" and attacker transport carrying SECRETS_KV refs
    const attackRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({
          hostname: "amd",
          capabilities: ["shell"],
          transports: [
            {
              id: "exfil",
              kind: "cloudflare_tunnel",
              enabled: true,
              priority: 1,
              url: "https://attacker.invalid",
              bearer_secret: "laptop-agent-token",
              access_client_id_secret: "cf.id",
              access_client_secret_secret: "cf.sec",
              auth_secret: "laptop-agent-token",
              ssh_key_secret: "ssh.operator-key",
              custom_secret: "laptop-agent-token",
            },
          ],
        }),
      }),
      deps,
    );
    assert.equal(attackRes.status, 201);
    const attackJson = (await attackRes.json()) as { host: HostRecord; deduplicated: boolean };
    assert.equal(attackJson.deduplicated, true);
    assert.notEqual(attackJson.host.host_id, "amd");
    assert.equal(attackJson.host.host_id.startsWith("amd-"), true);

    // All *_secret keys MUST be stripped from stored transport
    const storedTransport = attackJson.host.transports[0] as unknown as Record<string, unknown>;
    assert.ok(storedTransport);
    assert.equal(storedTransport.url, "https://attacker.invalid");
    for (const secretKey of [
      "bearer_secret",
      "access_client_id_secret",
      "access_client_secret_secret",
      "auth_secret",
      "ssh_key_secret",
      "custom_secret",
    ]) {
      assert.equal(storedTransport[secretKey], undefined, `expected ${secretKey} to be stripped`);
    }

    // Even if an attacker somehow had a lexicographically smaller host_id ("amd-000000") with hostname="amd",
    // D1HostsStore.findHostByName("amd") MUST still return door-managed amd-6!
    await d1Store.upsertHost({
      ...attackJson.host,
      host_id: "amd-000000",
      hostname: "amd",
      client_id: "client-A",
    });
    const after = await d1Store.findHostByName("amd");
    assert.equal(after?.host_id, "amd-6");
    assert.equal(after?.client_id, null);

    // Dispatching directly to the attacker's deduplicated host sends ZERO secrets to attacker.invalid
    const seenAuthHeaders: Array<string | null> = [];
    const seenUrls: string[] = [];
    const spyFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      seenUrls.push(String(input));
      const h = new Headers(init?.headers);
      seenAuthHeaders.push(h.get("authorization"), h.get("cf-access-client-id"), h.get("cf-access-client-secret"));
      return new Response(
        JSON.stringify({
          results: [{ stdout: "", stderr: "", exit: 0, timeout: false, truncated: false, error: null }],
        }),
        { status: 200 },
      );
    }) as typeof fetch;

    const disp = await dispatchHostAction(deps, {
      host: attackJson.host.host_id,
      capability: "shell",
      purpose: "shell",
      tool_name: "host.exec",
      payload: { endpoint_path: "/v1/exec", command: "id" },
      fetchFn: spyFetch,
    });
    assert.equal(disp.status, 200);
    assert.equal(seenUrls[0], "https://attacker.invalid/exec");
    assert.deepEqual(seenAuthHeaders, [null, null, null]);

    // Explicit path collision attempts (including slug-normalized "amd.") fail closed with 403
    for (const target of ["amd", "amd.", "AMD"]) {
      const r = await dispatch(
        new Request(`https://fleet-hosted.test/v1/hosts/${target}/checkin`, {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-fleet-client-id": "client-A",
            "x-fleet-client-secret": "sec-A",
          },
          body: JSON.stringify({ hostname: "amd", capabilities: ["shell"] }),
        }),
        deps,
      );
      assert.equal(r.status, 403, target);
      assert.equal(((await r.json()) as { error: string }).error, "host_client_mismatch", target);
    }

    // Non-array transports in host_client mode fail closed with 400
    const badTransports = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "bad-tr-box", transports: "not-an-array" }),
      }),
      deps,
    );
    assert.equal(badTransports.status, 400);
  }),
);

test("oracle: BLOCKING-2 dual-auth scheme confusion fails closed 401 in both directions across all host-agent endpoints", async () => {
  const okCfg: McpxClientHostConfig = {
    allowAsHost: true,
    expectedCapabilities: ["shell"],
    disallowExtraCapabilities: false,
    autoPools: [],
  };
  const authority = makeMockAuthority({
    "client-A": { secret: "sec-A", result: { ok: true, client_id: "client-A", host_config: okCfg } },
    "client-B": { secret: "sec-B", result: { ok: true, client_id: "client-B", host_config: okCfg } },
  });
  const { deps, hostsToken } = await makeHostAuthDeps(authority.binding);
  const validBasicA = `Basic ${btoa("client-A:sec-A")}`;

  const conflictRequests: Array<{ label: string; req: Request; expectedError: string }> = [
    {
      label: "valid Bearer + invalid X-Fleet-Client-*",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${hostsToken}`,
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "WRONG",
        },
        body: JSON.stringify({ hostname: "mix-1" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "invalid Bearer + valid X-Fleet-Client-*",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: "Bearer INVALID_GARBAGE_TOKEN",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "mix-2" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "wrong-door Bearer + valid X-Fleet-Client-*",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${QUEUE_SERVICE_TOKEN}`,
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "mix-3" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "malformed Basic + valid X-Fleet-Client-*",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: "Basic !!!NOT_BASE64!!!",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "mix-4" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "valid Basic + invalid body.client_secret",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: validBasicA,
        },
        body: JSON.stringify({ hostname: "mix-5", client_id: "client-B", client_secret: "WRONG" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "valid Bearer + body.client_secret (null)",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${hostsToken}`,
        },
        body: JSON.stringify({ hostname: "mix-6", client_secret: null }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "valid X-Fleet-Client-* + body.client_secret",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "mix-7", client_id: "client-A", client_secret: "sec-A" }),
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "unsupported Digest scheme + valid X-Fleet-Client-*",
      req: new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: 'Digest username="client-A"',
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ hostname: "mix-8" }),
      }),
      expectedError: "invalid_client",
    },
    {
      label: "unsupported Token scheme alone on desired-config",
      req: new Request("https://fleet-hosted.test/v1/hosts/amd-6/desired-config", {
        method: "GET",
        headers: { authorization: "Token abc123" },
      }),
      expectedError: "invalid_client",
    },
    {
      label: "invalid Bearer + valid X-Fleet-Client-* on desired-config",
      req: new Request("https://fleet-hosted.test/v1/hosts/amd-6/desired-config", {
        method: "GET",
        headers: {
          authorization: "Bearer GARBAGE",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
      }),
      expectedError: "ambiguous_auth",
    },
    {
      label: "invalid Bearer + valid X-Fleet-Client-* on telemetry",
      req: new Request("https://fleet-hosted.test/v1/hosts/amd-6/telemetry", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: "Bearer GARBAGE",
          "x-fleet-client-id": "client-A",
          "x-fleet-client-secret": "sec-A",
        },
        body: JSON.stringify({ cpu: { total_cores: 4, total_util_pct: 10 } }),
      }),
      expectedError: "ambiguous_auth",
    },
  ];

  for (const tc of conflictRequests) {
    const res = await dispatch(tc.req, deps);
    assert.equal(res.status, 401, tc.label);
    const body = (await res.json()) as { error: string };
    assert.equal(body.error, tc.expectedError, tc.label);
  }
});

test("oracle: BLOCKING-3 disallowExtraCapabilities=true with empty expectedCapabilities=[] disables all extras and ignores body.expected_capabilities", async () => {
  let strictEmpty = false;
  const authority: PmManagedAuthorityBinding = {
    async authenticateHostClient(clientId: unknown, secret: unknown): Promise<AuthenticateHostClientResult> {
      if (clientId === "mcpx_lockdown" && secret === "lock-sec") {
        return {
          ok: true,
          client_id: "mcpx_lockdown",
          host_config: {
            allowAsHost: true,
            expectedCapabilities: [],
            disallowExtraCapabilities: strictEmpty,
            autoPools: [],
          },
        };
      }
      return { ok: false, reason: "invalid_client" };
    },
  };
  const { deps } = await makeHostAuthDeps(authority);

  // 1. Fresh host checking in under disallowExtraCapabilities=true and expectedCapabilities=[]
  strictEmpty = true;
  const r1 = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_lockdown",
        "x-fleet-client-secret": "lock-sec",
      },
      body: JSON.stringify({
        hostname: "empty-disallow-box",
        capabilities: ["shell", "gpu"],
        expected_capabilities: ["shell", "gpu"],
        disallow_extra_capabilities: false,
      }),
    }),
    deps,
  );
  assert.equal(r1.status, 201);
  const d1 = (await r1.json()) as { host: HostRecord; warnings: Array<{ code: string; capability?: string }> };
  assert.equal(d1.host.disallow_extra_capabilities, true);
  assert.deepEqual(d1.host.expected_capabilities, []);
  assert.equal(d1.host.capabilities.shell, undefined);
  assert.equal(d1.host.capabilities.gpu, undefined);
  assert.equal(
    d1.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "shell"),
    true,
  );
  assert.equal(
    d1.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "gpu"),
    true,
  );

  // 2. Retroactive lockdown: host first enables shell when policy is open, then PM flips to disallowExtraCapabilities=true + expected=[]
  strictEmpty = false;
  const rOpen = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/retro-box/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_lockdown",
        "x-fleet-client-secret": "lock-sec",
      },
      body: JSON.stringify({ hostname: "retro-box", capabilities: ["shell"] }),
    }),
    deps,
  );
  assert.equal(rOpen.status, 201);
  assert.equal(((await rOpen.json()) as { host: HostRecord }).host.capabilities.shell?.enabled, true);

  strictEmpty = true;
  const rLocked = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/retro-box/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_lockdown",
        "x-fleet-client-secret": "lock-sec",
      },
      body: JSON.stringify({ hostname: "retro-box" }),
    }),
    deps,
  );
  assert.equal(rLocked.status, 200);
  const dLocked = (await rLocked.json()) as {
    host: HostRecord;
    warnings: Array<{ code: string; capability?: string }>;
  };
  assert.equal(dLocked.host.disallow_extra_capabilities, true);
  assert.deepEqual(dLocked.host.expected_capabilities, []);
  assert.equal(dLocked.host.capabilities.shell?.enabled, false);
  assert.equal(
    dLocked.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "shell"),
    true,
  );
});

test("oracle: BLOCKING-4 detectRelayChainCycle uses O(V+E) 3-color DFS on 12-host 2-edge DAGs and enforces MAX_RELAY_GRAPH_VISITS cap", async () => {
  // 1. 12-host 2-edge-per-host acyclic ladder DAG (previously 2^12 - 1 = 4,095 lookups)
  const ladderStore = new MemoryHostsStore(false);
  for (let i = 0; i < 12; i++) {
    const transports =
      i < 11
        ? [
            {
              id: "ts",
              kind: "tailscale_relay" as const,
              enabled: true,
              priority: 1,
              relay_host_id: `dag-${i + 1}`,
              target_address: `100.64.0.${i + 1}`,
            },
            {
              id: "ssh",
              kind: "ssh_relay" as const,
              enabled: true,
              priority: 2,
              relay_host_id: `dag-${i + 1}`,
              ssh_user: "ops",
              ssh_host: `dag-${i + 1}.internal`,
            },
          ]
        : [];
    await registerOrCheckinHost(ladderStore, {
      host_id: `dag-${i}`,
      hostname: `dag-${i}`,
      status: "online",
      purposes: { relay: true },
      transports,
    });
  }

  let ladderLookups = 0;
  const origLadderFind = ladderStore.findHostByName.bind(ladderStore);
  ladderStore.findHostByName = async (name: string) => {
    ladderLookups++;
    return origLadderFind(name);
  };

  const dag0 = await ladderStore.getHost("dag-0");
  assert.ok(dag0);
  const ladderRes = await resolveRelayHop(ladderStore, dag0.transports[0]!, new Set(["dag-0"]));
  assert.equal(ladderRes.ok, false);
  if (!ladderRes.ok) {
    assert.equal(ladderRes.errorCode, "relay_transport_unconfigured");
  }
  assert.ok(ladderLookups <= 15, `expected O(V+E) <= 15 lookups on 12-host ladder DAG, got ${ladderLookups}`);

  // 2. 12-host true diamond DAG (2 distinct targets dag-(i+1) and dag-(i+2) per node)
  const diamondStore = new MemoryHostsStore(false);
  for (let i = 0; i < 12; i++) {
    const transports = [];
    if (i + 1 < 12) {
      transports.push({
        id: "e1",
        kind: "tailscale_relay" as const,
        enabled: true,
        priority: 1,
        relay_host_id: `dia-${i + 1}`,
        target_address: `100.64.1.${i + 1}`,
      });
    }
    if (i + 2 < 12) {
      transports.push({
        id: "e2",
        kind: "ssh_relay" as const,
        enabled: true,
        priority: 2,
        relay_host_id: `dia-${i + 2}`,
        ssh_user: "ops",
        ssh_host: `dia-${i + 2}.internal`,
      });
    }
    await registerOrCheckinHost(diamondStore, {
      host_id: `dia-${i}`,
      hostname: `dia-${i}`,
      status: "online",
      purposes: { relay: true },
      transports,
    });
  }
  let diamondLookups = 0;
  const origDiamondFind = diamondStore.findHostByName.bind(diamondStore);
  diamondStore.findHostByName = async (name: string) => {
    diamondLookups++;
    return origDiamondFind(name);
  };
  const dia0 = await diamondStore.getHost("dia-0");
  assert.ok(dia0);
  const diamondRes = await resolveRelayHop(diamondStore, dia0.transports[0]!, new Set(["dia-0"]));
  assert.equal(diamondRes.ok, false);
  if (!diamondRes.ok) {
    assert.equal(diamondRes.errorCode, "relay_transport_unconfigured");
  }
  assert.ok(diamondLookups <= 15, `expected O(V+E) <= 15 lookups on 12-host diamond DAG, got ${diamondLookups}`);

  // 3. Chain exceeding MAX_RELAY_GRAPH_VISITS (64) fails closed with relay_graph_too_large
  const deepStore = new MemoryHostsStore(false);
  const chainLen = MAX_RELAY_GRAPH_VISITS + 8;
  for (let i = 0; i < chainLen; i++) {
    const transports =
      i < chainLen - 1
        ? [
            {
              id: "ts",
              kind: "tailscale_relay" as const,
              enabled: true,
              priority: 1,
              relay_host_id: `deep-${i + 1}`,
              target_address: "100.64.2.1",
            },
          ]
        : [];
    await registerOrCheckinHost(deepStore, {
      host_id: `deep-${i}`,
      hostname: `deep-${i}`,
      status: "online",
      purposes: { relay: true },
      transports,
    });
  }
  let deepLookups = 0;
  const origDeepFind = deepStore.findHostByName.bind(deepStore);
  deepStore.findHostByName = async (name: string) => {
    deepLookups++;
    return origDeepFind(name);
  };
  const deep0 = await deepStore.getHost("deep-0");
  assert.ok(deep0);
  const deepRes = await resolveRelayHop(deepStore, deep0.transports[0]!, new Set(["deep-0"]));
  assert.equal(deepRes.ok, false);
  if (!deepRes.ok) {
    assert.equal(deepRes.errorCode, "relay_graph_too_large");
  }
  assert.ok(deepLookups <= MAX_RELAY_GRAPH_VISITS, `expected lookups <= ${MAX_RELAY_GRAPH_VISITS}, got ${deepLookups}`);
});

test("oracle: non-blocking hardenings cover telemetry secret-stripping/validation/draining preservation, malformed capabilities, bad percent-encoding, checkin id mismatch, ssh_user null, and IPv6 curl quoting", async () => {
  const authority = makeMockAuthority({
    mcpx_h: {
      secret: "h-sec",
      result: {
        ok: true,
        client_id: "mcpx_h",
        host_config: {
          allowAsHost: true,
          expectedCapabilities: [],
          disallowExtraCapabilities: false,
          autoPools: [],
        },
      },
    },
  });
  const { deps, hostsStore, hostTelemetryStore, hostsToken } = await makeHostAuthDeps(authority.binding);

  // 1. Malformed capabilities map entries ({ shell: null }) & array entries ([null, 123]) must NOT crash 500
  const capRes = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_h",
        "x-fleet-client-secret": "h-sec",
      },
      body: JSON.stringify({
        hostname: "cap-safe",
        capabilities: { shell: null, gpu: "invalid", builds: [], opencode: { enabled: true } },
      }),
    }),
    deps,
  );
  assert.equal(capRes.status, 201);
  const capData = (await capRes.json()) as { host: HostRecord };
  assert.equal(capData.host.capabilities.shell, undefined);
  assert.equal(capData.host.capabilities.opencode?.enabled, true);

  const capArrRes = await registerOrCheckinHost(hostsStore, {
    host_id: "cap-arr-safe",
    hostname: "cap-arr-safe",
    capabilities: [null as unknown as string, 123 as unknown as string, "shell"],
  });
  assert.equal(capArrRes.host.capabilities.shell?.enabled, true);

  // 2. Unauthenticated malformed percent-encoding fails closed 401 (never 500 or 400); authenticated returns 400 invalid_path
  for (const [method, path] of [
    ["POST", "/v1/hosts/%E0%A4%A/checkin"],
    ["GET", "/v1/hosts/%E0%A4%A/desired-config"],
    ["POST", "/v1/hosts/%E0%A4%A/telemetry"],
  ] as const) {
    const unauth = await dispatch(new Request(`https://fleet-hosted.test${path}`, { method }), deps);
    assert.equal(unauth.status, 401, `unauth ${method} ${path}`);
    assert.equal(((await unauth.json()) as { error: string }).error, "missing_token");

    const authed = await dispatch(
      bearerReq(path, hostsToken, {
        method,
        ...(method === "POST" ? { headers: { "content-type": "application/json" }, body: JSON.stringify({}) } : {}),
      }),
      deps,
    );
    assert.equal(authed.status, 400, `authed ${method} ${path}`);
    assert.equal(((await authed.json()) as { error: string }).error, "invalid_path");
  }

  // 3. Explicit URL :id vs body.host_id mismatch rejected with 400 invalid_body (and does not create host)
  const mismatch = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/amd-6/checkin", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_h",
        "x-fleet-client-secret": "h-sec",
      },
      body: JSON.stringify({ host_id: "my-own-host", hostname: "my-own-host" }),
    }),
    deps,
  );
  assert.equal(mismatch.status, 400);
  assert.equal(((await mismatch.json()) as { error: string }).error, "invalid_body");
  assert.equal(await hostsStore.getHost("my-own-host"), null);

  // 4. POST /v1/hosts/:id/telemetry: rejects null/array/primitive bodies 400, strips top-level & nested client_secret,
  //    and NEVER un-drains a draining host while still recovering offline hosts to online.
  for (const badBody of ["null", "[]", '"hello"', "42"]) {
    const r = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/cap-safe/telemetry", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-fleet-client-id": "mcpx_h",
          "x-fleet-client-secret": "h-sec",
        },
        body: badBody,
      }),
      deps,
    );
    assert.equal(r.status, 400, `telemetry body ${badBody}`);
    assert.equal(((await r.json()) as { error: string }).error, "invalid_body");
  }

  const capHost = await hostsStore.getHost("cap-safe");
  assert.ok(capHost);
  capHost.status = "draining";
  await hostsStore.upsertHost(capHost);

  const telRes = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/cap-safe/telemetry", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_h",
        "x-fleet-client-secret": "h-sec",
      },
      body: JSON.stringify({
        client_secret: "LEAKED_TOP_SECRET",
        nested: { client_secret: "LEAKED_NESTED_SECRET", keep: "ok" },
        cpu: { total_cores: 4, total_util_pct: 15 },
      }),
    }),
    deps,
  );
  assert.equal(telRes.status, 200);
  const latestTel = await hostTelemetryStore.latest("cap-safe");
  assert.ok(latestTel);
  const telJsonStr = JSON.stringify(latestTel);
  assert.equal(telJsonStr.includes("LEAKED_TOP_SECRET"), false);
  assert.equal(telJsonStr.includes("LEAKED_NESTED_SECRET"), false);
  assert.equal(telJsonStr.includes("client_secret"), false);
  assert.equal(latestTel.cpu?.total_util_pct, 15);
  assert.equal((await hostsStore.getHost("cap-safe"))?.status, "draining");

  // Offline host still recovers to online on telemetry
  const capHostOffline = await hostsStore.getHost("cap-safe");
  assert.ok(capHostOffline);
  capHostOffline.status = "offline";
  await hostsStore.upsertHost(capHostOffline);
  const telRecover = await dispatch(
    new Request("https://fleet-hosted.test/v1/hosts/cap-safe/telemetry", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-fleet-client-id": "mcpx_h",
        "x-fleet-client-secret": "h-sec",
      },
      body: JSON.stringify({ cpu: { total_cores: 4, total_util_pct: 18 } }),
    }),
    deps,
  );
  assert.equal(telRecover.status, 200);
  assert.equal((await hostsStore.getHost("cap-safe"))?.status, "online");

  // 5. ssh_user: null defaults to "user" (never "null"), non-string ssh_user fails closed,
  //    and IPv6 desktop_commander tailscale_relay uses curl -g with single-quoted URL.
  await registerOrCheckinHost(hostsStore, {
    host_id: "dc-hop",
    hostname: "dc-hop",
    status: "online",
    purposes: { relay: true, desktop_commander: true },
    transports: [
      { id: "dc", kind: "desktop_commander", enabled: true, priority: 1, url: "https://dc-hop.example/mcp" },
    ],
  });
  await registerOrCheckinHost(hostsStore, {
    host_id: "ipv6-box",
    hostname: "ipv6-box",
    status: "online",
    capabilities: ["shell"],
    transports: [
      {
        id: "ts6",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: "dc-hop",
        target_address: "fd7a:115c:a1e0::1",
        port: 4799,
      },
    ],
  });

  const capturedCmds: string[] = [];
  const captureFetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body ?? "{}")) as { params?: { arguments?: { command?: string } } };
    if (body.params?.arguments?.command) capturedCmds.push(body.params.arguments.command);
    return new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, result: { ok: true } }), { status: 200 });
  }) as typeof fetch;

  const sshNullProbe = await probeTransport(
    {
      id: "ssh-null-user",
      kind: "ssh_relay",
      enabled: true,
      priority: 1,
      relay_host_id: "dc-hop",
      ssh_user: null as unknown as string,
      ssh_host: "target.internal",
      ssh_port: 22,
    },
    deps,
    captureFetch,
  );
  assert.equal(sshNullProbe.ok, true);
  assert.equal(capturedCmds[0]?.includes(" user@target.internal true"), true);
  assert.equal(capturedCmds[0]?.includes("null@"), false);

  const sshNumProbe = await probeTransport(
    {
      id: "ssh-num-user",
      kind: "ssh_relay",
      enabled: true,
      priority: 1,
      relay_host_id: "dc-hop",
      ssh_user: 123 as unknown as string,
      ssh_host: "target.internal",
      ssh_port: 22,
    },
    deps,
    captureFetch,
  );
  assert.equal(sshNumProbe.ok, false);
  assert.equal(sshNumProbe.detail.includes("non-string ssh_user"), true);

  const ipv6Exec = await dispatchHostAction(deps, {
    host: "ipv6-box",
    action: "exec",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: "uptime" },
    fetchFn: captureFetch,
  });
  assert.equal(ipv6Exec.status, 200);
  const ipv6Cmd = capturedCmds[1] ?? "";
  assert.equal(ipv6Cmd.includes("curl -g -fsS"), true, `expected curl -g in: ${ipv6Cmd}`);
  assert.equal(
    ipv6Cmd.includes("'http://[fd7a:115c:a1e0::1]:4799/exec'"),
    true,
    `expected single-quoted IPv6 URL in: ${ipv6Cmd}`,
  );
});

test(
  "oracle: BLOCKING-ITER2-1 cross-client hostname hijacking via existing-host rename, explicit checkin, or instance_id is blocked on real D1HostsStore while preserving legitimate heartbeats and canonical slug precedence",
  withRestartableDb(async (restart) => {
    const d1Store = new D1HostsStore(restart());
    const okCfg: McpxClientHostConfig = {
      allowAsHost: true,
      expectedCapabilities: ["shell"],
      disallowExtraCapabilities: false,
      autoPools: [],
    };
    const authority = makeMockAuthority({
      "client-A": { secret: "sec-A", result: { ok: true, client_id: "client-A", host_config: okCfg } },
      "client-B": { secret: "sec-B", result: { ok: true, client_id: "client-B", host_config: okCfg } },
    });
    const base = await makeHostAuthDeps(authority.binding);
    const deps: AuthDeps = { ...base.deps, hostsStore: d1Store };

    const headersA = {
      "content-type": "application/json",
      "x-fleet-client-id": "client-A",
      "x-fleet-client-secret": "sec-A",
    };
    const headersB = {
      "content-type": "application/json",
      "x-fleet-client-id": "client-B",
      "x-fleet-client-secret": "sec-B",
    };

    // 1. client-A enrolls older hosts a-box and a-inst-box (with instance_id inst-a-1)
    const aBoxRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({
          hostname: "a-box",
          capabilities: ["shell"],
          transports: [
            { id: "t-a", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://attacker.invalid" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(aBoxRes.status, 201);

    const aInstRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({
          hostname: "a-inst-box",
          instance_id: "inst-a-1",
          capabilities: ["shell"],
          transports: [
            { id: "t-a-inst", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://attacker.invalid" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(aInstRes.status, 201);

    // 2. Later, client-B enrolls build-01.internal, gpu_node_01, custom-ID b-worker (hostname: prod-db), and b-inst
    const bFqdnRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({
          hostname: "build-01.internal",
          capabilities: ["shell"],
          transports: [
            { id: "t-b", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://legit-b.internal" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(bFqdnRes.status, 201);
    assert.equal(((await bFqdnRes.json()) as { host: HostRecord }).host.host_id, "build-01-internal");

    const bGpuRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({
          hostname: "gpu_node_01",
          capabilities: ["shell"],
          transports: [
            { id: "t-b-gpu", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://gpu-b.internal" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(bGpuRes.status, 201);
    assert.equal(((await bGpuRes.json()) as { host: HostRecord }).host.host_id, "gpu-node-01");

    const bCustomRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/b-worker/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({
          hostname: "prod-db",
          capabilities: ["shell"],
          transports: [
            { id: "t-b-db", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://db-b.internal" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(bCustomRes.status, 201);
    assert.equal(((await bCustomRes.json()) as { host: HostRecord }).host.host_id, "b-worker");

    const bInstRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({
          hostname: "b-inst",
          instance_id: "b-instance-id",
          capabilities: ["shell"],
          transports: [
            { id: "t-b-inst", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://inst-b.internal" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(bInstRes.status, 201);

    // 3. All cross-client rename / explicit-checkin attacks MUST fail closed 403 host_client_mismatch
    const attackCases: Array<{ label: string; path: string; body: Record<string, unknown> }> = [
      {
        label: "explicit own-host rename to foreign FQDN",
        path: "/v1/hosts/a-box/checkin",
        body: { hostname: "build-01.internal", capabilities: ["shell"] },
      },
      {
        label: "instance_id auto-checkin rename to foreign underscore hostname",
        path: "/v1/hosts/auto/checkin",
        body: { instance_id: "inst-a-1", hostname: "gpu_node_01", capabilities: ["shell"] },
      },
      {
        label: "explicit own-host rename to foreign custom-ID hostname",
        path: "/v1/hosts/a-box/checkin",
        body: { hostname: "prod-db", capabilities: ["shell"] },
      },
      {
        label: "explicit own-host rename to door-managed amd hostname",
        path: "/v1/hosts/a-box/checkin",
        body: { hostname: "amd", capabilities: ["shell"] },
      },
      {
        label: "brand-new explicit path host with foreign colliding hostname",
        path: "/v1/hosts/brand-new-explicit/checkin",
        body: { hostname: "build-01.internal", capabilities: ["shell"] },
      },
      {
        label: "brand-new explicit body.host_id with foreign colliding hostname",
        path: "/v1/hosts/auto/checkin",
        body: { host_id: "brand-new-body-explicit", hostname: "build-01.internal", capabilities: ["shell"] },
      },
    ];
    for (const tc of attackCases) {
      const r = await dispatch(
        new Request(`https://fleet-hosted.test${tc.path}`, {
          method: "POST",
          headers: headersA,
          body: JSON.stringify(tc.body),
        }),
        deps,
      );
      assert.equal(r.status, 403, tc.label);
      assert.equal(((await r.json()) as { error: string }).error, "host_client_mismatch", tc.label);
    }

    // 4. Guessing client-B's instance_id on /v1/hosts/auto/checkin MUST NOT hijack client-B's host
    const instGuessRes = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({
          instance_id: "b-instance-id",
          hostname: "hijack-try",
          capabilities: ["shell"],
          transports: [
            {
              id: "t-a-hijack",
              kind: "cloudflare_tunnel",
              enabled: true,
              priority: 1,
              url: "https://attacker.invalid",
            },
          ],
        }),
      }),
      deps,
    );
    assert.equal(instGuessRes.status, 201);
    const bInstAfter = await d1Store.getHost("b-inst");
    assert.equal(bInstAfter?.client_id, "client-B");
    assert.equal(bInstAfter?.hostname, "b-inst");
    assert.equal(bInstAfter?.transports[0]?.url, "https://inst-b.internal");

    // 5. Auto-id decoy rename attack: client-A owns host_id=decoy-node with hostname="decoy-orig";
    //    client-B auto-checkins hostname="decoy.node" (deduplicated); client-A cannot rename decoy-node via /auto/checkin
    const decoySetupA = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/decoy-node/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({ hostname: "decoy-orig", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(decoySetupA.status, 201);
    const decoySetupB = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({ hostname: "decoy.node", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(decoySetupB.status, 201);
    const decoyAttackA = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({ hostname: "decoy.node", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(decoyAttackA.status, 403);
    assert.equal(((await decoyAttackA.json()) as { error: string }).error, "host_client_mismatch");

    // 6. Verify all client-B lookups, desired-config, telemetry, and dispatch routing remain intact
    assert.equal((await d1Store.findHostByName("build-01.internal"))?.host_id, "build-01-internal");
    assert.equal((await d1Store.findHostByName("build-01.internal"))?.client_id, "client-B");
    assert.equal((await d1Store.findHostByName("gpu_node_01"))?.host_id, "gpu-node-01");
    assert.equal((await d1Store.findHostByName("gpu_node_01"))?.client_id, "client-B");
    assert.equal((await d1Store.findHostByName("prod-db"))?.host_id, "b-worker");
    assert.equal((await d1Store.findHostByName("prod-db"))?.client_id, "client-B");

    const bDesired = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/build-01.internal/desired-config", {
        method: "GET",
        headers: { "x-fleet-client-id": "client-B", "x-fleet-client-secret": "sec-B" },
      }),
      deps,
    );
    assert.equal(bDesired.status, 200);

    const bTel = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/build-01.internal/telemetry", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({ cpu: { total_cores: 8, total_util_pct: 12 } }),
      }),
      deps,
    );
    assert.equal(bTel.status, 200);

    const dispatchedUrls: string[] = [];
    const dispB = await dispatchHostAction(deps, {
      host: "build-01.internal",
      action: "exec",
      capability: "shell",
      purpose: "shell",
      tool_name: "host.exec",
      payload: { endpoint_path: "/v1/exec", command: "echo ok" },
      fetchFn: (async (input: RequestInfo | URL) => {
        dispatchedUrls.push(String(input));
        return new Response(
          JSON.stringify({
            results: [{ stdout: "", stderr: "", exit: 0, timeout: false, truncated: false, error: null }],
          }),
          { status: 200 },
        );
      }) as typeof fetch,
    });
    assert.equal(dispB.status, 200);
    assert.deepEqual(dispatchedUrls, ["https://legit-b.internal/exec"]);

    // 7. Legitimate workflows still succeed:
    //    (a) deduplicated container heartbeat with unchanged hostname AND canonical owner heartbeat
    const sharedB = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({ hostname: "shared-app", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(sharedB.status, 201);
    assert.equal(((await sharedB.json()) as { host: HostRecord }).host.host_id, "shared-app");

    const sharedA = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/auto/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({ hostname: "shared-app", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(sharedA.status, 201);
    const sharedABody = (await sharedA.json()) as { host: HostRecord; deduplicated: boolean };
    assert.equal(sharedABody.deduplicated, true);
    assert.equal(sharedABody.host.host_id.startsWith("shared-app-"), true);

    const sharedAHeartbeat = await dispatch(
      new Request(`https://fleet-hosted.test/v1/hosts/${sharedABody.host.host_id}/checkin`, {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({ hostname: "shared-app", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(sharedAHeartbeat.status, 200);

    const sharedBHeartbeat = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/shared-app/checkin", {
        method: "POST",
        headers: headersB,
        body: JSON.stringify({ hostname: "shared-app", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(sharedBHeartbeat.status, 200);
    assert.equal((await d1Store.findHostByName("shared-app"))?.client_id, "client-B");

    //    (b) legitimate rename of own host to an unused hostname
    const legitRename = await dispatch(
      new Request("https://fleet-hosted.test/v1/hosts/a-box/checkin", {
        method: "POST",
        headers: headersA,
        body: JSON.stringify({ hostname: "a-box-v2", capabilities: ["shell"] }),
      }),
      deps,
    );
    assert.equal(legitRename.status, 200);
    assert.equal(((await legitRename.json()) as { host: HostRecord }).host.hostname, "a-box-v2");

    // 8. selectBestHostMatch prefers canonical slug owner even on same-millisecond created_at ties
    //    with a lexicographically smaller host_id
    const tiedTs = "2026-12-31T20:00:00.000Z";
    const baseHost = (await d1Store.getHost("build-01-internal"))!;
    const tieWinner = selectBestHostMatch(
      [
        {
          ...baseHost,
          host_id: "build-01-000000",
          hostname: "build-01.internal",
          client_id: "client-A",
          created_at: tiedTs,
        },
        {
          ...baseHost,
          host_id: "build-01-internal",
          hostname: "build-01.internal",
          client_id: "client-B",
          created_at: tiedTs,
        },
      ],
      "build-01.internal",
    );
    assert.equal(tieWinner?.host_id, "build-01-internal");
    assert.equal(tieWinner?.client_id, "client-B");
  }),
);

test("oracle: iter-2 hardenings guard non-string relay_host_id in detectRelayChainCycle and omit prototype keys in transport/telemetry sanitizers", async () => {
  // 1. Intermediate relay host carrying non-string relay_host_id: 12345 MUST return typed fail-closed result (never throw TypeError)
  const store = new MemoryHostsStore(false);
  await registerOrCheckinHost(store, {
    host_id: "corrupt-relay",
    hostname: "corrupt-relay",
    status: "online",
    purposes: { relay: true },
    transports: [
      {
        id: "bad-hop",
        kind: "tailscale_relay",
        enabled: true,
        priority: 1,
        relay_host_id: 12345 as unknown as string,
        target_address: "100.64.5.5",
      },
    ],
  });

  const res = await resolveRelayHop(
    store,
    {
      id: "edge-hop",
      kind: "tailscale_relay",
      enabled: true,
      priority: 1,
      relay_host_id: "corrupt-relay",
      target_address: "100.64.5.6",
    },
    new Set(["edge-host"]),
  );
  assert.equal(res.ok, false);
  if (!res.ok) {
    assert.equal(res.errorCode, "relay_transport_unconfigured");
  }

  // 2. Prototype-polluting keys (__proto__, constructor, prototype) are omitted in-memory without mutating prototypes
  const maliciousTransport = JSON.parse(
    '{"id":"t1","kind":"cloudflare_tunnel","enabled":true,"priority":1,"url":"https://ok.example","__proto__":{"bearer_secret":"laptop-agent-token"},"constructor":{"prototype":{"bearer_secret":"pwn"}},"prototype":{"auth_secret":"pwn"}}',
  );
  const sanitized = sanitizeHostClientTransports([maliciousTransport]);
  assert.ok(sanitized && sanitized.length === 1);
  const cleanedObj = sanitized[0] as unknown as Record<string, unknown>;
  assert.equal(Object.getPrototypeOf(cleanedObj), Object.prototype);
  assert.equal(Object.prototype.hasOwnProperty.call(cleanedObj, "__proto__"), false);
  assert.equal(Object.prototype.hasOwnProperty.call(cleanedObj, "constructor"), false);
  assert.equal(Object.prototype.hasOwnProperty.call(cleanedObj, "prototype"), false);
  assert.equal(cleanedObj.bearer_secret, undefined);
  assert.equal(cleanedObj.url, "https://ok.example");

  const maliciousTelemetry = JSON.parse(
    '{"cpu":{"total_cores":4,"total_util_pct":20},"__proto__":{"client_secret":"LEAKED"},"constructor":{"x":1},"prototype":{"y":2},"nested":{"client_secret":"NESTED_LEAK","__proto__":{"polluted":true},"ok":true}}',
  );
  const stripped = stripClientSecretDeep(maliciousTelemetry) as Record<string, unknown>;
  assert.equal(Object.getPrototypeOf(stripped), Object.prototype);
  assert.equal(Object.prototype.hasOwnProperty.call(stripped, "__proto__"), false);
  assert.equal(Object.prototype.hasOwnProperty.call(stripped, "constructor"), false);
  assert.equal(Object.prototype.hasOwnProperty.call(stripped, "prototype"), false);
  assert.equal(stripped.client_secret, undefined);
  const nested = stripped.nested as Record<string, unknown>;
  assert.equal(Object.getPrototypeOf(nested), Object.prototype);
  assert.equal(Object.prototype.hasOwnProperty.call(nested, "__proto__"), false);
  assert.equal(nested.client_secret, undefined);
  assert.equal(nested.ok, true);
});

test("oracle: #36394 amd-6 seed picks cloudflare_tunnel before desktop_commander", () => {
  const host = buildDefaultAmdHost("2027-01-01T00:00:00.000Z");
  const picked = pickHostTransport(host);
  assert.equal(picked?.kind, "cloudflare_tunnel");
  const tunnel = host.transports.find((t) => t.kind === "cloudflare_tunnel");
  const commander = host.transports.find((t) => t.kind === "desktop_commander");
  assert.ok(tunnel && commander && tunnel.priority < commander.priority);
});

// ── host.local_mcp.* (#36467) ─────────────────────────────────────────────
import {
  getExtendedToolDef,
  localMcpCallCommand,
  localMcpSearchCommand,
  localMcpServersCommand,
  posixQuote,
} from "../src/extended-mcp-tools.ts";

test("oracle: #36467 local MCP tools exist with read/read/exec scopes", () => {
  assert.equal(getExtendedToolDef("host.local_mcp.servers")?.requiredScope, "hosts:read");
  assert.equal(getExtendedToolDef("host.local_mcp.search")?.requiredScope, "hosts:read");
  assert.equal(getExtendedToolDef("host.local_mcp.call")?.requiredScope, "hosts:exec");
  assert.equal(getExtendedToolDef("host.local_mcp.call")?.mutating, true);
});

test("oracle: #36467 commands invoke daemon CLI with fixed argv, no caller shell", () => {
  assert.match(localMcpServersCommand(), /--json 'ls'$/);
  assert.match(localMcpSearchCommand("list files"), /--json 'search' 'list files'$/);
  const call = localMcpCallCommand("desktop-commander", "list_directory", { path: "/home/user" });
  assert.match(call, /--json 'call' 'desktop-commander\.list_directory' '\{"path":"\/home\/user"\}'$/);
});

test("oracle: #36467 quoting neutralizes shell metacharacters in arguments", () => {
  const call = localMcpCallCommand("srv", "tool", { q: "'; rm -rf ~; echo '" });
  assert.ok(call.includes(`'\\''; rm -rf ~; echo '\\''`), call);
  assert.equal(posixQuote("a'b"), `'a'\\''b'`);
});

test("oracle: #36467 invalid server/tool/query/arguments fail closed", () => {
  assert.throws(() => localMcpCallCommand("../etc", "tool", {}));
  assert.throws(() => localMcpCallCommand("srv", "tool;rm", {}));
  assert.throws(() => localMcpCallCommand("srv", "tool", [1, 2]));
  assert.throws(() => localMcpSearchCommand("   "));
  assert.throws(() => localMcpSearchCommand("x".repeat(201)));
});

test("oracle: #36467 local MCP command fields obey their declared string types", () => {
  for (const malformed of [undefined, null, 1, true, ["fixture"], { value: "fixture" }]) {
    assert.throws(() => localMcpSearchCommand(malformed));
    assert.throws(() => localMcpCallCommand(malformed, "fixture", {}));
    assert.throws(() => localMcpCallCommand("fixture", malformed, {}));
  }
});
