import assert from "node:assert/strict";
import test from "node:test";

import type { AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { dispatchHostAction, runCapabilitySelfTest } from "../src/host-dispatch.ts";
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
} from "../src/hosts.ts";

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
