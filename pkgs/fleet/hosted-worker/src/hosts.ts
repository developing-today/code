// Multi-host registry, capability/purpose matrix, 4 remote transport kinds,
// multi-container hostname deduplication, and host pools with least-busy
// round-robin selection.
//
// Low-write control-plane state lives in D1 (d1-hosts-store.ts) or an
// in-memory fixture store (tests/local dev). High-frequency telemetry NEVER
// touches D1 or R2 (see host-telemetry-store.ts).

import type { HostTelemetrySnapshot, HostTelemetryStore } from "./host-telemetry-store.ts";

export const HOST_PURPOSES = [
  "desktop_commander",
  "opencode",
  "openchamber",
  "mcpx_bridge",
  "builds",
  "queue_worker",
  "shell",
  "relay",
] as const;

export type HostPurpose = (typeof HOST_PURPOSES)[number];

export type HostStatus = "online" | "offline" | "degraded" | "draining";

export type HostTransportKind =
  | "cloudflare_tunnel"
  | "tailscale_relay"
  | "ssh_relay"
  | "desktop_commander";

export interface HostTransport {
  id: string;
  kind: HostTransportKind;
  enabled: boolean;
  priority: number;
  url?: string;
  tunnel_id?: string;
  relay_host_id?: string;
  target_address?: string;
  port?: number;
  ssh_user?: string;
  ssh_host?: string;
  ssh_port?: number;
  ssh_key_secret?: string;
  pinned_host_key?: string;
  access_client_id_secret?: string;
  access_client_secret_secret?: string;
  bearer_secret?: string;
  auth_secret?: string;
}

export interface HostCapabilityState {
  enabled: boolean;
  poolable: boolean;
  expected: boolean;
  present: boolean;
  config?: Record<string, unknown>;
  last_selftest_at?: string | null;
  last_selftest_ok?: boolean | null;
  last_selftest_detail?: string | null;
  last_selftest_latency_ms?: number | null;
}

export interface HostWarning {
  code: string;
  capability?: string;
  message: string;
  at: string;
}

export interface HostRecord {
  host_id: string;
  hostname: string;
  display_name: string;
  client_id?: string | null;
  instance_id?: string | null;
  status: HostStatus;
  enabled: boolean;
  purposes: Record<HostPurpose, boolean>;
  capabilities: Record<string, HostCapabilityState>;
  expected_capabilities: string[];
  disallow_extra_capabilities: boolean;
  warnings: HostWarning[];
  transports: HostTransport[];
  tags: string[];
  last_seen_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface PoolMember {
  host_id: string;
  drained: boolean;
  weight: number;
  auto_enrolled: boolean;
  added_at: string;
}

export interface HostPool {
  pool_id: string;
  name: string;
  description: string;
  enabled: boolean;
  required_capabilities: string[];
  wanted_capabilities: string[];
  excluded_capabilities: string[];
  selection_strategy: "least_busy_rr";
  auto_enroll: boolean;
  max_session_age_sec: number;
  rr_cursor?: number;
  members: PoolMember[];
  created_at: string;
  updated_at: string;
}

export interface HostSessionRecord {
  session_id: string;
  pool_id: string | null;
  pinned_host_id: string;
  created_at: string;
  last_used_at: string;
  max_age_sec: number;
  watch_pid: number | null;
  watch_pname: string | null;
  watch_mode: "pid" | "pname" | "both" | null;
  watch_status: "ok" | "invalidated" | "unverified";
  status: "active" | "closed";
  request_count: number;
}

export interface HostSessionEvent {
  seq?: number;
  session_id: string;
  host_id: string;
  pool_id: string | null;
  tool_name: string;
  transport_kind: string | null;
  ok: boolean;
  error_code: string | null;
  watch_checked: boolean;
  watch_valid: boolean | null;
  started_at: string;
  completed_at: string;
  duration_ms: number;
  request_summary: string;
  response_summary: string;
}

export interface HostsStore {
  listHosts(): Promise<HostRecord[]>;
  getHost(hostId: string): Promise<HostRecord | null>;
  findHostByName(name: string): Promise<HostRecord | null>;
  upsertHost(host: HostRecord): Promise<HostRecord>;
  deleteHost(hostId: string): Promise<boolean>;

  listPools(): Promise<HostPool[]>;
  getPool(poolId: string): Promise<HostPool | null>;
  upsertPool(pool: HostPool): Promise<HostPool>;
  deletePool(poolId: string): Promise<boolean>;
  advancePoolCursor(poolId: string): Promise<number>;

  listSessions(limit?: number): Promise<HostSessionRecord[]>;
  getSession(sessionId: string): Promise<HostSessionRecord | null>;
  upsertSession(session: HostSessionRecord): Promise<HostSessionRecord>;
  appendSessionEvent(event: HostSessionEvent): Promise<HostSessionEvent>;
  listSessionEvents(sessionId: string, limit?: number): Promise<HostSessionEvent[]>;
  countActiveSessionsByHost(): Promise<Map<string, number>>;
}

export const DEFAULT_MAX_SESSION_AGE_SEC = 3600;
const LEAST_BUSY_BAND = 5.0;

/** Default capability poolability rules. Direct/stateful host tasks can be overridden per host. */
export const DEFAULT_CAPABILITY_POOLABLE: Readonly<Record<string, boolean>> = {
  desktop_commander: true,
  opencode: true,
  openchamber: true,
  mcpx_bridge: false,
  builds: true,
  queue_worker: true,
  shell: true,
  relay: false,
  gpu: true,
};

export function defaultPurposes(enabled = true): Record<HostPurpose, boolean> {
  return {
    desktop_commander: enabled,
    opencode: enabled,
    openchamber: enabled,
    mcpx_bridge: enabled,
    builds: enabled,
    queue_worker: enabled,
    shell: enabled,
    relay: enabled,
  };
}

/**
 * Default amd-6 seed record mirroring doc/fleet-machine-registry.yaml.
 * Credential references are secret NAMES only, never values.
 */
export function buildDefaultAmdHost(nowIso = new Date().toISOString()): HostRecord {
  const caps: Record<string, HostCapabilityState> = {
    desktop_commander: { enabled: true, poolable: true, expected: true, present: true },
    opencode: { enabled: true, poolable: true, expected: true, present: true },
    openchamber: { enabled: true, poolable: true, expected: true, present: true },
    mcpx_bridge: { enabled: true, poolable: false, expected: true, present: true },
    builds: { enabled: true, poolable: true, expected: true, present: true },
    queue_worker: { enabled: true, poolable: true, expected: true, present: true },
    shell: { enabled: true, poolable: true, expected: true, present: true },
    relay: { enabled: true, poolable: false, expected: true, present: true },
    gpu: { enabled: false, poolable: true, expected: false, present: false },
  };
  return {
    host_id: "amd-6",
    hostname: "amd",
    display_name: "AMD Laptop (amd-6)",
    client_id: null,
    instance_id: null,
    status: "offline",
    enabled: true,
    purposes: defaultPurposes(true),
    capabilities: caps,
    expected_capabilities: [
      "desktop_commander",
      "opencode",
      "openchamber",
      "mcpx_bridge",
      "builds",
      "queue_worker",
      "shell",
      "relay",
    ],
    disallow_extra_capabilities: false,
    warnings: [],
    transports: [
      {
        id: "commander-door",
        kind: "desktop_commander",
        enabled: true,
        // #36394: tunnel first — host.exec must not ride commander by
        // default; commander stays as fallback / explicit tool surface.
        priority: 20,
        url: "https://commander.security.cab/mcp",
        bearer_secret: "desktop-commander.machine-bearer",
      },
      {
        id: "laptop-agent-cf",
        kind: "cloudflare_tunnel",
        enabled: true,
        priority: 10,
        url: "https://sandbox-link.security.cab",
        port: 4799,
        access_client_id_secret: "cloudflare.access.sandbox-link-client-id",
        access_client_secret_secret: "cloudflare.access.sandbox-link-client-secret",
        bearer_secret: "fleet.laptop-agent-token",
      },
      {
        id: "tailscale-amd-6",
        kind: "tailscale_relay",
        enabled: true,
        priority: 30,
        target_address: "100.99.113.103",
        port: 4799,
        auth_secret: "fleet.laptop-agent-token",
      },
      {
        id: "ssh-amd-6",
        kind: "ssh_relay",
        enabled: true,
        priority: 40,
        ssh_user: "user",
        ssh_host: "amd-6",
        ssh_port: 22,
        ssh_key_secret: "ssh.operator-key",
      },
    ],
    tags: ["laptop", "reference", "amd"],
    last_seen_at: null,
    created_at: nowIso,
    updated_at: nowIso,
  };
}

export function sanitizeSlug(raw: string, fallback = "host"): string {
  const cleaned = raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, "-")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "");
  return cleaned.slice(0, 64) || fallback;
}

function shortHash(input: string): string {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0).toString(16).padStart(8, "0").slice(0, 6);
}

export interface HostCheckinInput {
  host_id?: string;
  hostname: string;
  display_name?: string;
  client_id?: string | null;
  instance_id?: string | null;
  status?: HostStatus;
  capabilities?: string[] | Record<string, Partial<HostCapabilityState>>;
  expected_capabilities?: string[];
  disallow_extra_capabilities?: boolean;
  auto_pools?: string[];
  transports?: HostTransport[];
  purposes?: Partial<Record<HostPurpose, boolean>>;
  tags?: string[];
}

export interface HostCheckinResult {
  host: HostRecord;
  created: boolean;
  deduplicated: boolean;
  warnings: HostWarning[];
  enrolled_pools: string[];
  skipped_pools: Array<{ pool_id: string; reason: string }>;
}

function normalizeIncomingCapabilities(
  raw: HostCheckinInput["capabilities"],
): Record<string, Partial<HostCapabilityState>> {
  if (!raw || typeof raw !== "object") return {};
  if (Array.isArray(raw)) {
    const out: Record<string, Partial<HostCapabilityState>> = {};
    for (const cap of raw) {
      if (typeof cap !== "string") continue;
      const name = sanitizeSlug(cap, "").replace(/-/g, "_");
      if (name) out[name] = { present: true, enabled: true };
    }
    return out;
  }
  const out: Record<string, Partial<HostCapabilityState>> = {};
  for (const [k, v] of Object.entries(raw)) {
    const name = k.trim();
    if (!name || !v || typeof v !== "object" || Array.isArray(v)) continue;
    const obj = v as Record<string, unknown>;
    out[name] = {
      ...(typeof obj.enabled === "boolean" ? { enabled: obj.enabled } : {}),
      ...(typeof obj.poolable === "boolean" ? { poolable: obj.poolable } : {}),
      ...(typeof obj.expected === "boolean" ? { expected: obj.expected } : {}),
      ...(typeof obj.present === "boolean" ? { present: obj.present } : {}),
      ...(obj.config && typeof obj.config === "object" && !Array.isArray(obj.config)
        ? { config: obj.config as Record<string, unknown> }
        : {}),
    };
  }
  return out;
}

export function collidesWithHost(h: HostRecord, candidateSlug: string): boolean {
  const lower = candidateSlug.trim().toLowerCase();
  if (!lower) return false;
  return (
    h.host_id.toLowerCase() === lower ||
    sanitizeSlug(h.hostname, "") === lower ||
    h.hostname.trim().toLowerCase() === lower
  );
}

/**
 * Deterministic host lookup matching exact host_id first (case-insensitive),
 * then hostname preferring door-managed hosts (client_id == null), then the
 * canonical slug owner (host_id === sanitizeSlug(name)), then earliest
 * created_at so newly registered client hosts can never shadow existing hosts.
 */
export function selectBestHostMatch(hosts: readonly HostRecord[], name: string): HostRecord | null {
  const lower = name.trim().toLowerCase();
  if (!lower) return null;
  const exactId = hosts.find((h) => h.host_id.toLowerCase() === lower);
  if (exactId) return exactId;
  const byHostname = hosts.filter((h) => h.hostname.trim().toLowerCase() === lower);
  if (byHostname.length === 0) return null;
  const nameSlug = sanitizeSlug(name, "");
  byHostname.sort((a, b) => {
    const aDoor = a.client_id == null ? 0 : 1;
    const bDoor = b.client_id == null ? 0 : 1;
    if (aDoor !== bDoor) return aDoor - bDoor;
    const aCanon = nameSlug !== "" && a.host_id.toLowerCase() === nameSlug ? 0 : 1;
    const bCanon = nameSlug !== "" && b.host_id.toLowerCase() === nameSlug ? 0 : 1;
    if (aCanon !== bCanon) return aCanon - bCanon;
    return a.created_at.localeCompare(b.created_at) || a.host_id.localeCompare(b.host_id);
  });
  return byHostname[0] ?? null;
}

/**
 * Register or check in a host.
 *
 * - Supports multiple containers reusing the same `client_id` and even the
 *   same `hostname`: colliding hostnames with distinct `instance_id`s
 *   automatically receive unique `host_id = <hostname>-<short_hash>`.
 * - Distinct hostnames register independently; collisions against any existing
 *   host's `host_id` or `hostname` owned by another client or the door force
 *   deduplication so existing hosts can never be shadowed.
 * - Emits `missing_expected_capability` warnings for absent expected caps.
 * - Honors `disallow_extra_capabilities`: flags extras without enabling them,
 *   including when `expected_capabilities` is empty (deny-all extras).
 * - Auto-enrolls the host into matching `auto_pools` and pools with
 *   `auto_enroll: true` when required capabilities are satisfied.
 */
export async function registerOrCheckinHost(
  store: HostsStore,
  input: HostCheckinInput,
  nowIso = new Date().toISOString(),
): Promise<HostCheckinResult> {
  const existingHosts = await store.listHosts();
  const rawHostname = typeof input.hostname === "string" ? input.hostname : "";
  const cleanHostname = sanitizeSlug(rawHostname, "host");
  const explicitHostId = typeof input.host_id === "string" ? input.host_id.trim() : "";
  const instanceId = typeof input.instance_id === "string" ? input.instance_id.trim() || null : null;
  const clientId = typeof input.client_id === "string" ? input.client_id.trim() || null : null;

  let existing: HostRecord | undefined;
  let hostId: string;
  let deduplicated = false;

  if (explicitHostId) {
    hostId = sanitizeSlug(explicitHostId, cleanHostname);
    existing = existingHosts.find((h) => h.host_id === hostId);
  } else if (instanceId) {
    existing = existingHosts.find(
      (h) => h.instance_id === instanceId && (!clientId || h.client_id === clientId),
    );
    if (existing) {
      hostId = existing.host_id;
    } else {
      const hostnameTaken = existingHosts.some((h) => collidesWithHost(h, cleanHostname));
      if (hostnameTaken) {
        hostId = `${cleanHostname}-${shortHash(`${clientId ?? ""}:${instanceId}`)}`;
        deduplicated = true;
      } else {
        hostId = cleanHostname;
      }
    }
  } else {
    const byId = existingHosts.find((h) => h.host_id === cleanHostname);
    const foreignOrOtherCollision = existingHosts.some(
      (h) =>
        collidesWithHost(h, cleanHostname) &&
        (h.host_id !== cleanHostname || (clientId && h.client_id !== clientId) || Boolean(h.instance_id)),
    );
    if (byId && !((clientId && byId.client_id !== clientId) || Boolean(byId.instance_id))) {
      existing = byId;
      hostId = byId.host_id;
    } else if (byId || foreignOrOtherCollision) {
      hostId = `${cleanHostname}-${shortHash(`${clientId ?? ""}:${nowIso}`)}`;
      deduplicated = true;
    } else {
      hostId = cleanHostname;
    }
  }

  // Ensure uniqueness if a hash collision occurred on an auto-assigned host_id.
  if (!explicitHostId && !existing && existingHosts.some((h) => collidesWithHost(h, hostId))) {
    let seq = 2;
    while (existingHosts.some((h) => collidesWithHost(h, `${cleanHostname}-${seq}`))) seq++;
    hostId = `${cleanHostname}-${seq}`;
    deduplicated = true;
  }

  const incomingCaps = normalizeIncomingCapabilities(input.capabilities);
  const expectedCaps = Array.isArray(input.expected_capabilities)
    ? input.expected_capabilities.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
    : (existing?.expected_capabilities ?? []);
  const disallowExtra = input.disallow_extra_capabilities ?? existing?.disallow_extra_capabilities ?? false;
  const expectedSet = new Set(expectedCaps);

  const capabilities: Record<string, HostCapabilityState> = existing ? { ...existing.capabilities } : {};
  const warnings: HostWarning[] = [];

  // Process reported capabilities.
  for (const [capName, patch] of Object.entries(incomingCaps)) {
    const isExpected = expectedSet.has(capName);
    const alreadyExists = Object.prototype.hasOwnProperty.call(capabilities, capName);
    if (disallowExtra && !isExpected) {
      warnings.push({
        code: "extra_capability_disallowed",
        capability: capName,
        message: `Capability '${capName}' was reported by ${hostId} but is disallowed by client policy.`,
        at: nowIso,
      });
      if (alreadyExists && capabilities[capName]) {
        capabilities[capName] = {
          ...capabilities[capName]!,
          enabled: false,
          present: patch.present ?? capabilities[capName]!.present,
        };
      }
      continue;
    }
    const prev = capabilities[capName];
    capabilities[capName] = {
      enabled: patch.enabled ?? prev?.enabled ?? true,
      poolable: patch.poolable ?? prev?.poolable ?? DEFAULT_CAPABILITY_POOLABLE[capName] ?? true,
      expected: isExpected || (prev?.expected ?? false),
      present: patch.present ?? true,
      config: patch.config ?? prev?.config,
      last_selftest_at: prev?.last_selftest_at ?? null,
      last_selftest_ok: prev?.last_selftest_ok ?? null,
      last_selftest_detail: prev?.last_selftest_detail ?? null,
      last_selftest_latency_ms: prev?.last_selftest_latency_ms ?? null,
    };
  }

  // Retroactively disable any previously-recorded extra capabilities when policy disallows extras.
  if (disallowExtra) {
    for (const [capName, state] of Object.entries(capabilities)) {
      if (!expectedSet.has(capName) && state.enabled) {
        capabilities[capName] = { ...state, enabled: false };
        if (!warnings.some((w) => w.code === "extra_capability_disallowed" && w.capability === capName)) {
          warnings.push({
            code: "extra_capability_disallowed",
            capability: capName,
            message: `Capability '${capName}' on ${hostId} was disabled because it is disallowed by client policy.`,
            at: nowIso,
          });
        }
      }
    }
  }

  // Validate expected capabilities are present.
  for (const exp of expectedCaps) {
    const state = capabilities[exp];
    if (!state || !state.present) {
      capabilities[exp] = {
        enabled: state?.enabled ?? false,
        poolable: state?.poolable ?? DEFAULT_CAPABILITY_POOLABLE[exp] ?? true,
        expected: true,
        present: false,
        config: state?.config,
        last_selftest_at: state?.last_selftest_at ?? null,
        last_selftest_ok: state?.last_selftest_ok ?? null,
        last_selftest_detail: state?.last_selftest_detail ?? null,
        last_selftest_latency_ms: state?.last_selftest_latency_ms ?? null,
      };
      warnings.push({
        code: "missing_expected_capability",
        capability: exp,
        message: `Expected capability '${exp}' is missing on host '${hostId}'.`,
        at: nowIso,
      });
    }
  }

  const purposes: Record<HostPurpose, boolean> = existing
    ? { ...existing.purposes }
    : defaultPurposes(true);
  if (input.purposes && typeof input.purposes === "object" && !Array.isArray(input.purposes)) {
    for (const [k, v] of Object.entries(input.purposes)) {
      if ((HOST_PURPOSES as readonly string[]).includes(k) && typeof v === "boolean") {
        purposes[k as HostPurpose] = v;
      }
    }
  }

  const validStatus: HostStatus =
    input.status === "online" ||
    input.status === "offline" ||
    input.status === "degraded" ||
    input.status === "draining"
      ? input.status
      : "online";

  const host: HostRecord = {
    host_id: hostId,
    hostname: rawHostname.trim() || hostId,
    display_name: (typeof input.display_name === "string" ? input.display_name.trim() : "") || existing?.display_name || hostId,
    client_id: clientId ?? existing?.client_id ?? null,
    instance_id: instanceId ?? existing?.instance_id ?? null,
    status: validStatus,
    enabled: existing?.enabled ?? true,
    purposes,
    capabilities,
    expected_capabilities: [...expectedSet],
    disallow_extra_capabilities: disallowExtra,
    warnings,
    transports: Array.isArray(input.transports) ? input.transports : (existing?.transports ?? []),
    tags: Array.isArray(input.tags)
      ? input.tags.filter((x): x is string => typeof x === "string")
      : (existing?.tags ?? []),
    last_seen_at: nowIso,
    created_at: existing?.created_at ?? nowIso,
    updated_at: nowIso,
  };

  await store.upsertHost(host);

  // Auto-enroll into requested pools + auto_enroll pools that this host qualifies for.
  const allPools = await store.listPools();
  const requestedPools = new Set(input.auto_pools ?? []);
  const enrolledPools: string[] = [];
  const skippedPools: Array<{ pool_id: string; reason: string }> = [];

  for (const pool of allPools) {
    const wantsJoin = requestedPools.has(pool.pool_id) || pool.auto_enroll;
    if (!wantsJoin || !pool.enabled) continue;
    const alreadyMember = pool.members.some((m) => m.host_id === host.host_id);
    if (alreadyMember) {
      enrolledPools.push(pool.pool_id);
      continue;
    }
    const eligibility = hostSatisfiesPool(host, pool);
    if (!eligibility.ok) {
      if (requestedPools.has(pool.pool_id)) {
        skippedPools.push({ pool_id: pool.pool_id, reason: eligibility.reason });
      }
      continue;
    }
    pool.members.push({
      host_id: host.host_id,
      drained: false,
      weight: 1,
      auto_enrolled: true,
      added_at: nowIso,
    });
    pool.updated_at = nowIso;
    await store.upsertPool(pool);
    enrolledPools.push(pool.pool_id);
  }

  return {
    host,
    created: !existing,
    deduplicated,
    warnings,
    enrolled_pools: enrolledPools,
    skipped_pools: skippedPools,
  };
}

export function hostHasCapability(host: HostRecord, capability: string): boolean {
  const cap = host.capabilities[capability];
  return !!cap && cap.enabled && cap.present;
}

export function hostSatisfiesPool(
  host: HostRecord,
  pool: HostPool,
): { ok: true } | { ok: false; reason: string } {
  for (const req of pool.required_capabilities) {
    if (!hostHasCapability(host, req)) {
      return { ok: false, reason: `missing_required_capability:${req}` };
    }
  }
  for (const excl of pool.excluded_capabilities) {
    if (hostHasCapability(host, excl)) {
      return { ok: false, reason: `has_excluded_capability:${excl}` };
    }
  }
  return { ok: true };
}

export interface PoolSelectionCandidate {
  host_id: string;
  status: HostStatus;
  score: number;
  cpu_util_pct: number | null;
  ram_used_pct: number | null;
  active_sessions: number;
  wanted_matched: string[];
  weight: number;
}

export type PoolSelectionResult =
  | {
      ok: true;
      host: HostRecord;
      score: number;
      rr_cursor: number;
      candidates: PoolSelectionCandidate[];
      strategy: "least_busy_rr";
    }
  | {
      ok: false;
      status: number;
      error: string;
      message: string;
      remediation?: string;
      direct_hosts?: string[];
      candidates?: PoolSelectionCandidate[];
    };

function cryptoRandomIndex(bound: number, randomFn?: () => number): number {
  if (bound <= 1) return 0;
  if (randomFn) {
    const v = randomFn();
    const clamped = Number.isFinite(v) ? Math.min(Math.max(v, 0), 1 - Number.EPSILON) : 0;
    return Math.floor(clamped * bound);
  }
  // Unbiased rejection sampling over Uint32 range [0, 2^32) backed by crypto.getRandomValues.
  const maxRange = 0x1_0000_0000;
  const limit = maxRange - (maxRange % bound);
  const buf = new Uint32Array(1);
  while (true) {
    crypto.getRandomValues(buf);
    const sample = buf[0]!;
    if (sample < limit) {
      return sample % bound;
    }
  }
}

function shuffleTieGroupInPlace<T>(items: T[], start: number, end: number, randomFn?: () => number): void {
  for (let i = end - 1; i > start; i--) {
    const offset = cryptoRandomIndex(i - start + 1, randomFn);
    const j = start + offset;
    const tmp = items[i]!;
    items[i] = items[j]!;
    items[j] = tmp;
  }
}

export function computeHostLoadScore(
  host: HostRecord,
  pool: HostPool,
  telemetry: HostTelemetrySnapshot | null,
  activeSessions: number,
  weight: number,
): { score: number; wantedMatched: string[] } {
  const cpuUtil = telemetry?.cpu?.total_util_pct ?? 50; // unknown load treated neutrally
  const ramUtil = telemetry?.ram?.used_pct ?? 50;
  const baseLoad = cpuUtil * 0.55 + ramUtil * 0.25 + activeSessions * 8;
  const wantedMatched = pool.wanted_capabilities.filter((cap) => hostHasCapability(host, cap));
  const wantedBonus = wantedMatched.length * 10;
  const statusPenalty = host.status === "degraded" ? 40 : 0;
  const safeWeight = Math.max(weight, 0.1);
  return {
    score: Math.round(((baseLoad - wantedBonus + statusPenalty) / safeWeight) * 100) / 100,
    wantedMatched,
  };
}

/**
 * Select the least-busy eligible host from a pool using telemetry + active
 * session counts + wanted-capability bonus, round-robining within the
 * least-busy band.
 */
export async function selectHostFromPool(
  store: HostsStore,
  telemetryStore: HostTelemetryStore,
  poolId: string,
  opts: {
    capability?: string;
    purpose?: HostPurpose;
    excludeHostIds?: readonly string[];
    advanceCursor?: boolean;
    randomFn?: () => number;
  } = {},
): Promise<PoolSelectionResult> {
  const pool = await store.getPool(poolId);
  if (!pool) {
    return { ok: false, status: 404, error: "pool_not_found", message: `Host pool '${poolId}' does not exist.` };
  }
  if (!pool.enabled) {
    return { ok: false, status: 503, error: "pool_disabled", message: `Host pool '${poolId}' is disabled.` };
  }

  const allHosts = await store.listHosts();
  const hostMap = new Map(allHosts.map((h) => [h.host_id, h]));

  // Enforce non-poolable capability rule before routing.
  if (opts.capability) {
    const isDefaultNonPoolable = DEFAULT_CAPABILITY_POOLABLE[opts.capability] === false;
    const memberHostsWithCap = pool.members
      .map((m) => hostMap.get(m.host_id))
      .filter((h): h is HostRecord => !!h && hostHasCapability(h, opts.capability!));
    const anyNonPoolable = memberHostsWithCap.some((h) => h.capabilities[opts.capability!]?.poolable === false);
    if (isDefaultNonPoolable || anyNonPoolable) {
      const directHosts = allHosts
        .filter((h) => h.enabled && hostHasCapability(h, opts.capability!))
        .map((h) => h.host_id);
      return {
        ok: false,
        status: 409,
        error: "capability_not_poolable",
        message: `Capability '${opts.capability}' cannot be pooled and must target a direct host.`,
        remediation:
          directHosts.length > 0
            ? `Pass host: "${directHosts[0]}" instead of pool: "${poolId}".`
            : `No direct host currently has '${opts.capability}' enabled.`,
        direct_hosts: directHosts,
      };
    }
  }

  const excluded = new Set(opts.excludeHostIds ?? []);
  const eligible: Array<{ host: HostRecord; member: PoolMember }> = [];
  for (const member of pool.members) {
    if (member.drained || excluded.has(member.host_id)) continue;
    const host = hostMap.get(member.host_id);
    if (!host || !host.enabled) continue;
    if (host.status === "offline" || host.status === "draining") continue;
    if (!hostSatisfiesPool(host, pool).ok) continue;
    if (opts.capability && !hostHasCapability(host, opts.capability)) continue;
    if (opts.purpose && !host.purposes[opts.purpose]) continue;
    eligible.push({ host, member });
  }

  if (eligible.length === 0) {
    return {
      ok: false,
      status: 503,
      error: "pool_no_eligible_hosts",
      message: `No online eligible hosts available in pool '${poolId}'${opts.capability ? ` for capability '${opts.capability}'` : ""}${opts.purpose ? ` and purpose '${opts.purpose}'` : ""}.`,
      remediation: `Check host status on /settings/hosts or target a direct host explicitly.`,
    };
  }

  // Prefer online hosts over degraded hosts when any online host exists.
  const onlineOnly = eligible.filter((e) => e.host.status === "online");
  const poolToScore = onlineOnly.length > 0 ? onlineOnly : eligible;

  // Telemetry is a scoring input, never a gate: a telemetry backend
  // outage must not make pools uncallable (live 2027-01-01: Turso
  // telemetry reads 502'd and pool select/exec failed with them).
  // Score without snapshots instead.
  let telemetryMap: Awaited<ReturnType<HostTelemetryStore["latestAll"]>>;
  try {
    telemetryMap = await telemetryStore.latestAll(poolToScore.map((e) => e.host.host_id));
  } catch {
    telemetryMap = new Map();
  }
  const sessionCounts = await store.countActiveSessionsByHost();

  const scored: Array<{ host: HostRecord; candidate: PoolSelectionCandidate }> = poolToScore.map(
    ({ host, member }) => {
      const snap = telemetryMap.get(host.host_id) ?? null;
      const activeSessions = sessionCounts.get(host.host_id) ?? 0;
      const { score, wantedMatched } = computeHostLoadScore(host, pool, snap, activeSessions, member.weight);
      return {
        host,
        candidate: {
          host_id: host.host_id,
          status: host.status,
          score,
          cpu_util_pct: snap?.cpu?.total_util_pct ?? null,
          ram_used_pct: snap?.ram?.used_pct ?? null,
          active_sessions: activeSessions,
          wanted_matched: wantedMatched,
          weight: member.weight,
        },
      };
    },
  );

  // Sort ascending by score, then shuffle each equal-score tie group using
  // unbiased Fisher-Yates backed by crypto.getRandomValues (eliminating alphabetical bias).
  scored.sort((a, b) => a.candidate.score - b.candidate.score || a.host.host_id.localeCompare(b.host.host_id));
  for (let groupStart = 0; groupStart < scored.length; ) {
    const groupScore = scored[groupStart]!.candidate.score;
    let groupEnd = groupStart + 1;
    while (groupEnd < scored.length && scored[groupEnd]!.candidate.score === groupScore) {
      groupEnd++;
    }
    if (groupEnd - groupStart > 1) {
      shuffleTieGroupInPlace(scored, groupStart, groupEnd, opts.randomFn);
    }
    groupStart = groupEnd;
  }

  const minScore = scored[0]!.candidate.score;
  const band = scored.filter((s) => s.candidate.score <= minScore + LEAST_BUSY_BAND);

  const cursor =
    opts.advanceCursor !== false
      ? await store.advancePoolCursor(poolId)
      : typeof pool.rr_cursor === "number" && Number.isFinite(pool.rr_cursor) && pool.rr_cursor >= 0
        ? Math.floor(pool.rr_cursor)
        : 0;
  const picked = band[cursor % band.length]!;

  return {
    ok: true,
    host: picked.host,
    score: picked.candidate.score,
    rr_cursor: cursor,
    candidates: scored.map((s) => s.candidate),
    strategy: "least_busy_rr",
  };
}

// ---------------------------------------------------------------------------
// In-memory fixture store (local/dev/tests)
// ---------------------------------------------------------------------------

export class MemoryHostsStore implements HostsStore {
  private readonly hosts = new Map<string, HostRecord>();
  private readonly pools = new Map<string, HostPool>();
  private readonly sessions = new Map<string, HostSessionRecord>();
  private readonly events: HostSessionEvent[] = [];
  private nextSeq = 1;
  private seeded = false;

  constructor(seedAmd = true) {
    this.seeded = true;
    if (seedAmd) {
      const amd = buildDefaultAmdHost();
      this.hosts.set(amd.host_id, amd);
    }
  }

  private ensureSeed(): void {
    if (!this.seeded && this.hosts.size === 0) {
      const amd = buildDefaultAmdHost();
      this.hosts.set(amd.host_id, amd);
      this.seeded = true;
    }
  }

  async listHosts(): Promise<HostRecord[]> {
    this.ensureSeed();
    return [...this.hosts.values()].map((h) => structuredClone(h));
  }

  async getHost(hostId: string): Promise<HostRecord | null> {
    this.ensureSeed();
    const h = this.hosts.get(hostId);
    return h ? structuredClone(h) : null;
  }

  async findHostByName(name: string): Promise<HostRecord | null> {
    this.ensureSeed();
    const direct = this.hosts.get(name.trim());
    if (direct) return structuredClone(direct);
    const match = selectBestHostMatch([...this.hosts.values()], name);
    return match ? structuredClone(match) : null;
  }

  async upsertHost(host: HostRecord): Promise<HostRecord> {
    const clone = structuredClone(host);
    this.hosts.set(clone.host_id, clone);
    this.seeded = true;
    return structuredClone(clone);
  }

  async deleteHost(hostId: string): Promise<boolean> {
    const existed = this.hosts.delete(hostId);
    if (existed) {
      for (const pool of this.pools.values()) {
        pool.members = pool.members.filter((m) => m.host_id !== hostId);
      }
    }
    return existed;
  }

  async listPools(): Promise<HostPool[]> {
    return [...this.pools.values()].map((p) => structuredClone(p));
  }

  async getPool(poolId: string): Promise<HostPool | null> {
    const p = this.pools.get(poolId);
    return p ? structuredClone(p) : null;
  }

  async upsertPool(pool: HostPool): Promise<HostPool> {
    const clone = structuredClone(pool);
    this.pools.set(clone.pool_id, clone);
    return structuredClone(clone);
  }

  async deletePool(poolId: string): Promise<boolean> {
    return this.pools.delete(poolId);
  }

  async advancePoolCursor(poolId: string): Promise<number> {
    const pool = this.pools.get(poolId);
    if (!pool) return 0;
    const current =
      typeof pool.rr_cursor === "number" && Number.isFinite(pool.rr_cursor) && pool.rr_cursor >= 0
        ? Math.floor(pool.rr_cursor)
        : 0;
    pool.rr_cursor = current + 1;
    return current;
  }

  async listSessions(limit = 50): Promise<HostSessionRecord[]> {
    return [...this.sessions.values()]
      .sort((a, b) => b.last_used_at.localeCompare(a.last_used_at))
      .slice(0, Math.max(1, Math.min(limit, 200)))
      .map((s) => structuredClone(s));
  }

  async getSession(sessionId: string): Promise<HostSessionRecord | null> {
    const s = this.sessions.get(sessionId);
    return s ? structuredClone(s) : null;
  }

  async upsertSession(session: HostSessionRecord): Promise<HostSessionRecord> {
    const clone = structuredClone(session);
    this.sessions.set(clone.session_id, clone);
    return structuredClone(clone);
  }

  async appendSessionEvent(event: HostSessionEvent): Promise<HostSessionEvent> {
    const saved: HostSessionEvent = { ...structuredClone(event), seq: this.nextSeq++ };
    this.events.push(saved);
    return structuredClone(saved);
  }

  async listSessionEvents(sessionId: string, limit = 100): Promise<HostSessionEvent[]> {
    return this.events
      .filter((e) => e.session_id === sessionId)
      .slice(-Math.max(1, Math.min(limit, 500)))
      .map((e) => structuredClone(e));
  }

  async countActiveSessionsByHost(): Promise<Map<string, number>> {
    const counts = new Map<string, number>();
    for (const s of this.sessions.values()) {
      if (s.status !== "active") continue;
      counts.set(s.pinned_host_id, (counts.get(s.pinned_host_id) ?? 0) + 1);
    }
    return counts;
  }
}
