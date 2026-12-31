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
import { dispatchHostAction, probeTransport, runCapabilitySelfTest } from "../src/host-dispatch.ts";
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
  registerOrCheckinHost,
  selectHostFromPool,
  type HostPool,
  type HostRecord,
} from "../src/hosts.ts";
import { dispatch } from "../src/router.ts";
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
  assert.equal(first.warnings.some((w) => w.code === "missing_expected_capability" && w.capability === "opencode"), true);
  assert.equal(first.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "gpu"), true);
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
  assert.equal(events.some((e) => e.tool_name === "session.failover"), true);
});

test("oracle: per-capability self-test and dispatch work across configured transports", async () => {
  const store = new MemoryHostsStore(false);
  const telemetry = new MemoryHostTelemetryStore();
  await registerOrCheckinHost(store, {
    host_id: "box-1",
    hostname: "box-1",
    capabilities: ["shell", "desktop_commander"],
    transports: [
      { id: "cf", kind: "cloudflare_tunnel", enabled: true, priority: 1, url: "https://box-1.example.com" },
    ],
  });
  const deps = makeDeps(store, telemetry);
  const mockFetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url.endsWith("/healthz")) return new Response("ok", { status: 200 });
    return new Response(JSON.stringify({ stdout: "hello" }), { status: 200 });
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
});

test("oracle: telemetry store selects Supabase, Turso, Neon, or ephemeral memory and never falls back to D1/R2", async () => {
  assert.equal(resolveHostTelemetryStore({}).backend, "ephemeral_memory");

  const seen: string[] = [];
  const fakeFetch = (async (input: RequestInfo | URL, _init?: RequestInit) => {
    seen.push(String(input));
    return new Response(JSON.stringify([{ host_id: "h1", snapshot: { host_id: "h1", hostname: "h1", captured_at: "t" } }]), {
      status: 200,
    });
  }) as typeof fetch;

  const supa = new SupabasePostgrestTelemetryStore("https://proj.supabase.co", "svc", fakeFetch);
  await supa.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(seen[0]?.includes("/rest/v1/host_telemetry_latest"), true);
  assert.equal(seen[1]?.includes("/rest/v1/host_telemetry_samples"), true);

  const turso = new TursoHranaTelemetryStore("libsql://db-org.turso.io", "tok", (async () =>
    new Response(JSON.stringify({ results: [{ type: "ok" }, { type: "ok" }] }), { status: 200 })) as typeof fetch);
  await turso.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(turso.backend, "turso_hrana");

  const neon = new NeonHttpTelemetryStore("https://neon.example/sql", "postgres://u:p@h/db", (async () =>
    new Response(JSON.stringify({ rows: [] }), { status: 200 })) as typeof fetch);
  await neon.ingest({ host_id: "h1", hostname: "h1", captured_at: "2026-12-31T00:00:00Z" });
  assert.equal(neon.backend, "neon_http");
});

// ---------------------------------------------------------------------------
// P1-4: Host Client Auth & Auto-Hydration via PM_MANAGED_AUTHORITY
// ---------------------------------------------------------------------------

function makeMockAuthority(
  clients: Record<string, { secret: string; result: AuthenticateHostClientResult }>,
): { binding: PmManagedAuthorityBinding; calls: Array<{ clientId: unknown; secret: unknown }> } {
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

test("oracle: P1-4 all 3 credential carriers authenticate host-agent routes, preserve priority, and never store or echo client_secret", async () => {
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

  // 4. Priority check: X-Fleet-Client-* beats Basic and body credentials
  const prioCheckin = await dispatch(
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
  assert.equal(prioCheckin.status, 201);
  const prioJson = (await prioCheckin.json()) as { host: HostRecord };
  assert.equal(prioJson.host.client_id, "mcpx_hdr");

  // 5. Standard Bearer hosts-door token still works seamlessly on all 3 routes
  const doorCheckin = await dispatch(
    bearerReq("/v1/hosts/door-box/checkin", hostsToken, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ hostname: "door-box", capabilities: ["shell"] }),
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
  assert.equal(data.warnings.some((w) => w.code === "missing_expected_capability" && w.capability === "builds"), true);
  assert.equal(data.warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === "gpu"), true);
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
  for (const badBasic of ["Basic !!!", `Basic ${btoa("nocolon")}`, `Basic ${btoa(":onlysecret")}`, `Basic ${btoa("onlyid:")}`, "Basic"]) {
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

test("oracle: P1-6 probeTransport & selftest over cloudflare_tunnel relay send relay auth headers and fail honestly on ok=false or HTTP 502", async () => {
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

  const deps: AuthDeps = { config: configFromEnv({}), hostsStore: store, hostTelemetryStore: telemetry, secretsStore: secrets };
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
  assert.equal(calls[0]?.url, "https://bastion.example.com/v1/relay/probe");
  assert.equal(calls[0]?.headers["cf-access-client-id"], "cf-id-val");
  assert.equal(calls[0]?.headers["cf-access-client-secret"], "cf-sec-val");
  assert.equal(calls[0]?.headers["authorization"], "Bearer relay-bearer-val");
  assert.equal(calls[0]?.body.mode, "tailscale_relay");
  assert.equal(calls[0]?.body.target_address, "100.64.0.10");

  responseMode = "body_false";
  const bodyFalseRes = await runCapabilitySelfTest(deps, "edge-ts", "shell", mockFetch);
  assert.equal(bodyFalseRes?.results[0]?.ok, false);
  assert.equal(bodyFalseRes?.results[0]?.detail.includes("tailscale ping timeout"), true);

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

  const deps: AuthDeps = { config: configFromEnv({}), hostsStore: store, hostTelemetryStore: telemetry, secretsStore: secrets };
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
      return new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, error: { code: -32000, message: "exec denied" } }), { status: 200 });
    }
    if (mode === "is_error") {
      return new Response(
        JSON.stringify({ jsonrpc: "2.0", id: 1, result: { isError: true, content: [{ type: "text", text: "host unreachable" }] } }),
        { status: 200 },
      );
    }
    return new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, result: { content: [{ type: "text", text: "pong" }] } }), { status: 200 });
  }) as typeof fetch;

  const tsProbe = await probeTransport(tsHost.transports[0]!, deps, mockFetch, 6000, tsHost, new Set([tsHost.host_id]));
  assert.equal(tsProbe.ok, true);
  assert.equal(commands[0], "tailscale ping -c 1 --timeout=5s 100.64.1.20");

  const sshProbe = await probeTransport(sshHost.transports[0]!, deps, mockFetch, 6000, sshHost, new Set([sshHost.host_id]));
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

test("oracle: P1-6 dispatchHostAction executes and configures over cloudflare_tunnel and desktop_commander relays with auth headers and injection-safe base64 encoding", async () => {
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

  const deps: AuthDeps = { config: configFromEnv({}), hostsStore: store, hostTelemetryStore: telemetry, secretsStore: secrets };
  const recorded: Array<{ url: string; headers: Headers; body: Record<string, unknown> }> = [];
  const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
    recorded.push({ url: String(input), headers: new Headers(init?.headers), body });
    return new Response(JSON.stringify({ jsonrpc: "2.0", id: 1, ok: true, result: { ok: true } }), { status: 200 });
  }) as typeof fetch;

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

  // 2. cloudflare_tunnel relay for both exec and configure
  const cfExec = await dispatchHostAction(deps, {
    host: "target-cf-relay",
    action: "exec",
    capability: "shell",
    purpose: "shell",
    tool_name: "host.exec",
    payload: { endpoint_path: "/v1/exec", command: "uname -a" },
    fetchFn: mockFetch,
  });
  assert.equal(cfExec.status, 200);
  assert.equal(recorded[1]?.url, "https://relay-cf.example.com/v1/relay");
  assert.equal(recorded[1]?.headers.get("cf-access-client-id"), "cf-id-1");
  assert.equal(recorded[1]?.headers.get("authorization"), "Bearer cf-tok-1");
  assert.equal(recorded[1]?.body.action, "exec");

  const cfCfg = await dispatchHostAction(deps, {
    host: "target-cf-relay",
    action: "configure",
    tool_name: "host.configure",
    payload: { endpoint_path: "/v1/configure", config_patch: { enabled: true }, repair: true },
    fetchFn: mockFetch,
  });
  assert.equal(cfCfg.status, 200);
  assert.equal(recorded[2]?.body.action, "configure");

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
  const tsCmd = ((recorded[3]?.body.params as { arguments: { command: string } }).arguments.command);
  assert.equal(tsCmd.includes(nastyCommand), false);
  assert.equal(tsCmd.includes("http://100.64.2.2:4799/v1/exec"), true);
  const b64Match = /^printf '%s' '([A-Za-z0-9+/=]+)' \| base64 -d \| /.exec(tsCmd);
  assert.ok(b64Match);
  const decodedPayload = JSON.parse(Buffer.from(b64Match[1]!, "base64").toString("utf8")) as { command: string };
  assert.equal(decodedPayload.command, nastyCommand);

  // 4. desktop_commander ssh_relay configure
  const dcSshCfg = await dispatchHostAction(deps, {
    host: "target-dc-ssh",
    action: "configure",
    tool_name: "host.configure",
    payload: { endpoint_path: "/v1/configure", config_patch: { tag: "v'2" } },
    fetchFn: mockFetch,
  });
  assert.equal(dcSshCfg.status, 200);
  const sshCmd = ((recorded[4]?.body.params as { arguments: { command: string } }).arguments.command);
  assert.equal(
    sshCmd.includes("ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new -p 22 deploy@target-ssh.internal fleet host relay-apply --action configure"),
    true,
  );
  assert.equal(recorded[4]?.headers.get("cf-access-client-id"), "dc-id-1");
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
      transports: [{ id: "r1", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "cyc-b", target_address: "100.64.9.1" }],
    })
  ).host;
  await registerOrCheckinHost(store, {
    host_id: "cyc-b",
    hostname: "cyc-b",
    status: "online",
    capabilities: ["shell"],
    purposes: { relay: true },
    transports: [{ id: "r2", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "cyc-a", target_address: "100.64.9.2" }],
  });

  const deps = makeDeps(store, telemetry);
  const cases: Array<{ label: string; host: HostRecord; expectSubstr: string }> = [
    {
      label: "missing relay host",
      host: {
        ...cycA,
        host_id: "t-missing",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "does-not-exist", target_address: "100.64.0.1" }],
      },
      expectSubstr: "not found",
    },
    {
      label: "disabled relay host",
      host: {
        ...cycA,
        host_id: "t-disabled",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-disabled", target_address: "100.64.0.1" }],
      },
      expectSubstr: "disabled",
    },
    {
      label: "offline relay host",
      host: {
        ...cycA,
        host_id: "t-offline",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-offline", target_address: "100.64.0.1" }],
      },
      expectSubstr: "offline",
    },
    {
      label: "relay purpose disabled",
      host: {
        ...cycA,
        host_id: "t-nopurp",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-no-purpose", target_address: "100.64.0.1" }],
      },
      expectSubstr: "relay purpose disabled",
    },
    {
      label: "self-cycle A -> A",
      host: {
        ...cycA,
        host_id: "cyc-self",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "cyc-self", target_address: "100.64.0.1" }],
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
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", target_address: "100.64.0.1; id" }],
      },
      expectSubstr: "unsafe target_address",
    },
    {
      label: "leading dash option injection in target_address",
      host: {
        ...cycA,
        host_id: "t-inj-2",
        transports: [{ id: "x", kind: "ssh_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", ssh_user: "ops", ssh_host: "-oProxyCommand=id" }],
      },
      expectSubstr: "unsafe ssh_host",
    },
    {
      label: "invalid ssh_user",
      host: {
        ...cycA,
        host_id: "t-inj-3",
        transports: [{ id: "x", kind: "ssh_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", ssh_user: "root;id", ssh_host: "box.internal" }],
      },
      expectSubstr: "unsafe ssh_user",
    },
    {
      label: "port 0",
      host: {
        ...cycA,
        host_id: "t-port-0",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", target_address: "100.64.0.1", port: 0 }],
      },
      expectSubstr: "invalid port",
    },
    {
      label: "port 70000",
      host: {
        ...cycA,
        host_id: "t-port-hi",
        transports: [{ id: "x", kind: "ssh_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", ssh_user: "ops", ssh_host: "box.internal", ssh_port: 70000 }],
      },
      expectSubstr: "invalid port",
    },
    {
      label: "port NaN",
      host: {
        ...cycA,
        host_id: "t-port-nan",
        transports: [{ id: "x", kind: "tailscale_relay", enabled: true, priority: 1, relay_host_id: "relay-valid", target_address: "100.64.0.1", port: Number.NaN }],
      },
      expectSubstr: "invalid port",
    },
  ];

  // Register self-cycle host so findHostByName resolves it to verify cycle check specifically
  await store.upsertHost(cases.find((c) => c.label === "self-cycle A -> A")!.host);

  for (const tc of cases) {
    const res = await probeTransport(tc.host.transports[0]!, deps, neverFetch, 6000, tc.host, new Set([tc.host.host_id]));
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
  assert.ok((counts.get("alpha") ?? 0) > 0, `expected 'alpha' to be picked at least once in 40 trials, got ${JSON.stringify([...counts])}`);
  assert.ok((counts.get("zeta") ?? 0) > 0, `expected 'zeta' to be picked at least once in 40 trials, got ${JSON.stringify([...counts])}`);
});
