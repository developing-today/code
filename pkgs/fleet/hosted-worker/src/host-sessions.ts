// Sticky host session resolution, staleness checks, and watched PID/pname
// invalidation engine with detailed friendly error messages.

import type { HostTelemetrySnapshot, HostTelemetryStore } from "./host-telemetry-store.ts";
import {
  DEFAULT_MAX_SESSION_AGE_SEC,
  hostHasCapability,
  selectHostFromPool,
  type HostPurpose,
  type HostRecord,
  type HostSessionEvent,
  type HostSessionRecord,
  type HostsStore,
} from "./hosts.ts";

export interface WatchSpec {
  pid?: number | null;
  pname?: string | null;
  mode?: "pid" | "pname" | "both";
}

export interface SessionTargetOptions {
  host?: string;
  pool?: string;
  session_id?: string;
  capability?: string;
  purpose?: HostPurpose;
  max_session_age_sec?: number;
  age_basis?: "last_used" | "created";
  watch?: WatchSpec;
  allow_new_host?: boolean;
  allow_new?: boolean;
  allow_stale_session?: boolean;
  allow_invalidated_watch?: boolean;
  nowMs?: number;
}

export interface WatchEvaluation {
  checked: boolean;
  valid: boolean | null;
  detail: string;
}

export type SessionResolveResult =
  | {
      ok: true;
      session: HostSessionRecord;
      host: HostRecord;
      created: boolean;
      failed_over: boolean;
      watch: WatchEvaluation;
    }
  | {
      ok: false;
      status: number;
      error: string;
      message: string;
      remediation: string;
      details: Record<string, unknown>;
    };

function deriveWatchMode(spec: WatchSpec): "pid" | "pname" | "both" | null {
  const hasPid = typeof spec.pid === "number" && Number.isFinite(spec.pid) && spec.pid > 0;
  const hasPname = typeof spec.pname === "string" && spec.pname.trim().length > 0;
  if (spec.mode) {
    if (spec.mode === "both" && hasPid && hasPname) return "both";
    if (spec.mode === "pid" && hasPid) return "pid";
    if (spec.mode === "pname" && hasPname) return "pname";
  }
  if (hasPid && hasPname) return "both";
  if (hasPid) return "pid";
  if (hasPname) return "pname";
  return null;
}

export function evaluateWatchAgainstTelemetry(
  watchPid: number | null,
  watchPname: string | null,
  watchMode: "pid" | "pname" | "both" | null,
  telemetry: HostTelemetrySnapshot | null,
): WatchEvaluation {
  if (!watchMode || (!watchPid && !watchPname)) {
    return { checked: false, valid: null, detail: "no watch configured" };
  }
  if (!telemetry) {
    return {
      checked: false,
      valid: null,
      detail: "no telemetry snapshot available to verify watched process",
    };
  }

  const watched = telemetry.watched_processes ?? [];
  const allProcs = [
    ...(telemetry.top_cpu ?? []),
    ...(telemetry.top_memory ?? []),
    ...(telemetry.top_disk ?? []),
  ];

  const matchByPid = (pid: number): { alive: boolean; pname: string | null } => {
    const w = watched.find((item) => item.pid === pid);
    if (w) return { alive: w.alive, pname: w.actual_pname ?? w.pname ?? null };
    const p = allProcs.find((item) => item.pid === pid);
    if (p) return { alive: true, pname: p.pname };
    return { alive: false, pname: null };
  };

  const hasPname = (pname: string): boolean => {
    const needle = pname.trim().toLowerCase();
    if (watched.some((item) => item.alive && (item.actual_pname ?? item.pname ?? "").toLowerCase() === needle)) {
      return true;
    }
    return allProcs.some((item) => item.pname.toLowerCase() === needle);
  };

  if (watchMode === "pid" && watchPid) {
    const obs = matchByPid(watchPid);
    return obs.alive
      ? { checked: true, valid: true, detail: `PID ${watchPid} is alive (${obs.pname ?? "unknown"}).` }
      : { checked: true, valid: false, detail: `Watched PID ${watchPid} is no longer running.` };
  }

  if (watchMode === "pname" && watchPname) {
    const found = hasPname(watchPname);
    return found
      ? { checked: true, valid: true, detail: `Process '${watchPname}' is running.` }
      : { checked: true, valid: false, detail: `Watched process name '${watchPname}' is no longer running.` };
  }

  if (watchMode === "both" && watchPid && watchPname) {
    const obs = matchByPid(watchPid);
    if (!obs.alive) {
      return {
        checked: true,
        valid: false,
        detail: `Watched PID ${watchPid} ('${watchPname}') is no longer running.`,
      };
    }
    if ((obs.pname ?? "").toLowerCase() !== watchPname.trim().toLowerCase()) {
      return {
        checked: true,
        valid: false,
        detail: `Watched PID ${watchPid} appears to have been reused: expected '${watchPname}', observed '${obs.pname ?? "unknown"}'.`,
      };
    }
    return {
      checked: true,
      valid: true,
      detail: `Watched PID ${watchPid} matches '${watchPname}'.`,
    };
  }

  return { checked: false, valid: null, detail: "incomplete watch specification" };
}

/**
 * Resolve a target host + sticky session for any host/pool/commander/agent call.
 * Fails closed with rich, actionable error messages on:
 *   - `session_too_old` (override: `allow_stale_session: true`)
 *   - `session_host_unavailable` (override: `allow_new_host: true` / `allow_new: true`)
 *   - `session_watch_invalidated` (override: `allow_invalidated_watch: true`)
 */
export async function resolveHostSession(
  store: HostsStore,
  telemetryStore: HostTelemetryStore,
  opts: SessionTargetOptions,
): Promise<SessionResolveResult> {
  const nowMs = opts.nowMs ?? Date.now();
  const nowIso = new Date(nowMs).toISOString();
  const allowNew = opts.allow_new_host === true || opts.allow_new === true;

  // Case 1: Resuming an existing session_id
  if (opts.session_id?.trim()) {
    const sid = opts.session_id.trim();
    const session = await store.getSession(sid);
    if (!session) {
      return {
        ok: false,
        status: 404,
        error: "session_not_found",
        message: `Session '${sid}' was not found.`,
        remediation: "Omit session_id to open a new session, or check GET /v1/hosts/sessions.",
        details: { session_id: sid },
      };
    }
    if (session.status === "closed") {
      return {
        ok: false,
        status: 409,
        error: "session_closed",
        message: `Session '${sid}' is already closed.`,
        remediation: "Omit session_id to start a new session.",
        details: { session_id: sid, pinned_host_id: session.pinned_host_id },
      };
    }

    // 1a. Age / staleness check
    const maxAgeSec = opts.max_session_age_sec ?? session.max_age_sec ?? DEFAULT_MAX_SESSION_AGE_SEC;
    const basisIso = opts.age_basis === "created" ? session.created_at : session.last_used_at;
    const ageSec = Math.max(0, Math.floor((nowMs - Date.parse(basisIso)) / 1000));
    if (ageSec > maxAgeSec && !opts.allow_stale_session) {
      return {
        ok: false,
        status: 409,
        error: "session_too_old",
        message: `Session '${sid}' is too old (${ageSec}s since ${opts.age_basis === "created" ? "creation" : "last use"}, limit ${maxAgeSec}s).`,
        remediation:
          "Pass allow_stale_session: true to continue using this aged session, or omit session_id to open a fresh session.",
        details: {
          session_id: sid,
          age_sec: ageSec,
          max_age_sec: maxAgeSec,
          pinned_host_id: session.pinned_host_id,
          last_used_at: session.last_used_at,
          created_at: session.created_at,
        },
      };
    }

    // 1b. Pinned host availability check
    let host = await store.getHost(session.pinned_host_id);
    let failedOver = false;
    const hostAvailable =
      !!host &&
      host.enabled &&
      host.status !== "offline" &&
      host.status !== "draining" &&
      (!opts.capability || hostHasCapability(host, opts.capability)) &&
      (!opts.purpose || host.purposes[opts.purpose]);

    if (!hostAvailable) {
      if (!allowNew) {
        return {
          ok: false,
          status: 503,
          error: "session_host_unavailable",
          message: host
            ? `Session '${sid}' is pinned to host '${host.host_id}', which is currently ${!host.enabled ? "disabled" : host.status}${host.last_seen_at ? ` (last seen ${host.last_seen_at})` : ""}.`
            : `Session '${sid}' is pinned to host '${session.pinned_host_id}', which is no longer registered.`,
          remediation: session.pool_id
            ? `Pass allow_new_host: true (or allow_new: true) to fail over to another eligible host in pool '${session.pool_id}', or wait until '${session.pinned_host_id}' returns online.`
            : "Pass allow_new_host: true with a target host or pool, or wait for the pinned host to return online.",
          details: {
            session_id: sid,
            pinned_host_id: session.pinned_host_id,
            host_status: host?.status ?? "missing",
            host_enabled: host?.enabled ?? false,
            last_seen_at: host?.last_seen_at ?? null,
            pool_id: session.pool_id,
          },
        };
      }

      // Caller explicitly opted in to failover.
      if (opts.host?.trim()) {
        const direct = await store.findHostByName(opts.host);
        if (!direct || !direct.enabled || direct.status === "offline") {
          return {
            ok: false,
            status: 503,
            error: "failover_host_unavailable",
            message: `Requested failover host '${opts.host}' is unavailable.`,
            remediation: "Pick an online host or target a pool with available members.",
            details: { session_id: sid, requested_host: opts.host },
          };
        }
        host = direct;
      } else {
        const poolId = opts.pool?.trim() || session.pool_id;
        if (!poolId) {
          return {
            ok: false,
            status: 409,
            error: "no_failover_pool",
            message: `Session '${sid}' cannot fail over automatically because it is not attached to a pool.`,
            remediation: "Specify an explicit host or pool alongside allow_new_host: true.",
            details: { session_id: sid, pinned_host_id: session.pinned_host_id },
          };
        }
        const sel = await selectHostFromPool(store, telemetryStore, poolId, {
          capability: opts.capability,
          purpose: opts.purpose,
          excludeHostIds: [session.pinned_host_id],
        });
        if (!sel.ok) {
          return {
            ok: false,
            status: sel.status,
            error: sel.error,
            message: sel.message,
            remediation: sel.remediation ?? "Wait for an eligible host to come online.",
            details: { session_id: sid, pool_id: poolId },
          };
        }
        host = sel.host;
      }

      const previousHostId = session.pinned_host_id;
      session.pinned_host_id = host.host_id;
      failedOver = true;
      await store.appendSessionEvent({
        session_id: session.session_id,
        host_id: host.host_id,
        pool_id: session.pool_id,
        tool_name: "session.failover",
        transport_kind: null,
        ok: true,
        error_code: null,
        watch_checked: false,
        watch_valid: null,
        started_at: nowIso,
        completed_at: nowIso,
        duration_ms: 0,
        request_summary: `failover from ${previousHostId} to ${host.host_id}`,
        response_summary: "allow_new_host=true",
      });
    }

    // Update watch spec if caller supplied a new one.
    if (opts.watch) {
      const mode = deriveWatchMode(opts.watch);
      if (mode) {
        session.watch_pid = opts.watch.pid ?? null;
        session.watch_pname = opts.watch.pname?.trim() || null;
        session.watch_mode = mode;
      }
    }

    // 1c. Watched PID / pname invalidation check (skip if just failed over to a brand new host unless explicitly requested).
    // Telemetry outage degrades the watch to unverified, never blocks exec.
    let telemetry: Awaited<ReturnType<typeof telemetryStore.latest>>;
    try {
      telemetry = await telemetryStore.latest(host!.host_id);
    } catch {
      telemetry = null;
    }
    const watch = failedOver
      ? { checked: false, valid: null, detail: "watch skipped after explicit failover to a new host" }
      : evaluateWatchAgainstTelemetry(session.watch_pid, session.watch_pname, session.watch_mode, telemetry);

    if (watch.checked && watch.valid === false && !opts.allow_invalidated_watch) {
      session.watch_status = "invalidated";
      await store.upsertSession(session);
      return {
        ok: false,
        status: 409,
        error: "session_watch_invalidated",
        message: `Session '${sid}' watch check failed on host '${host!.host_id}': ${watch.detail}`,
        remediation:
          "Pass allow_invalidated_watch: true to execute anyway, or omit session_id to open a new session.",
        details: {
          session_id: sid,
          host_id: host!.host_id,
          watch_pid: session.watch_pid,
          watch_pname: session.watch_pname,
          watch_mode: session.watch_mode,
          detail: watch.detail,
        },
      };
    }

    session.watch_status = watch.checked ? (watch.valid ? "ok" : "invalidated") : "unverified";
    session.last_used_at = nowIso;
    session.request_count += 1;
    await store.upsertSession(session);

    return { ok: true, session, host: host!, created: false, failed_over: failedOver, watch };
  }

  // Case 2: Opening a new session targeting a direct host OR a pool.
  let chosenHost: HostRecord;
  let poolId: string | null = null;
  let maxAgeSec = opts.max_session_age_sec ?? DEFAULT_MAX_SESSION_AGE_SEC;

  if (opts.host?.trim()) {
    const found = await store.findHostByName(opts.host);
    if (!found) {
      return {
        ok: false,
        status: 404,
        error: "host_not_found",
        message: `Host '${opts.host}' is not registered.`,
        remediation: "Check available hosts via GET /v1/hosts or host.list.",
        details: { host: opts.host },
      };
    }
    if (!found.enabled || found.status === "offline") {
      return {
        ok: false,
        status: 503,
        error: "host_unavailable",
        message: `Host '${found.host_id}' is currently ${!found.enabled ? "disabled" : found.status}${found.last_seen_at ? ` (last seen ${found.last_seen_at})` : ""}.`,
        remediation: "Wait for the host to come online, enable it on /settings/hosts, or target a pool.",
        details: { host_id: found.host_id, status: found.status, enabled: found.enabled },
      };
    }
    if (opts.purpose && !found.purposes[opts.purpose]) {
      return {
        ok: false,
        status: 403,
        error: "host_purpose_disabled",
        message: `Host '${found.host_id}' has purpose '${opts.purpose}' disabled.`,
        remediation: `Enable purpose '${opts.purpose}' for '${found.host_id}' on /settings/hosts.`,
        details: { host_id: found.host_id, purpose: opts.purpose },
      };
    }
    if (opts.capability && !hostHasCapability(found, opts.capability)) {
      return {
        ok: false,
        status: 403,
        error: "host_capability_unavailable",
        message: `Host '${found.host_id}' does not have capability '${opts.capability}' enabled and present.`,
        remediation: `Enable/verify '${opts.capability}' on '${found.host_id}' via /settings/hosts.`,
        details: { host_id: found.host_id, capability: opts.capability },
      };
    }
    chosenHost = found;
  } else if (opts.pool?.trim()) {
    poolId = opts.pool.trim();
    const pool = await store.getPool(poolId);
    if (pool) {
      maxAgeSec = opts.max_session_age_sec ?? pool.max_session_age_sec ?? DEFAULT_MAX_SESSION_AGE_SEC;
    }
    const sel = await selectHostFromPool(store, telemetryStore, poolId, {
      capability: opts.capability,
      purpose: opts.purpose,
    });
    if (!sel.ok) {
      return {
        ok: false,
        status: sel.status,
        error: sel.error,
        message: sel.message,
        remediation: sel.remediation ?? "Specify a direct online host or check pool membership.",
        details: { pool_id: poolId, ...(sel.direct_hosts ? { direct_hosts: sel.direct_hosts } : {}) },
      };
    }
    chosenHost = sel.host;
  } else {
    return {
      ok: false,
      status: 400,
      error: "missing_target",
      message: "Either host, pool, or session_id must be provided.",
      remediation: 'Pass host: "amd-6", pool: "<pool_id>", or an existing session_id.',
      details: {},
    };
  }

  const watchMode = opts.watch ? deriveWatchMode(opts.watch) : null;
  const session: HostSessionRecord = {
    session_id: `hs_${crypto.randomUUID().replace(/-/g, "")}`,
    pool_id: poolId,
    pinned_host_id: chosenHost.host_id,
    created_at: nowIso,
    last_used_at: nowIso,
    max_age_sec: maxAgeSec,
    watch_pid: opts.watch?.pid ?? null,
    watch_pname: opts.watch?.pname?.trim() || null,
    watch_mode: watchMode,
    watch_status: "unverified",
    status: "active",
    request_count: 1,
  };
  await store.upsertSession(session);

  return {
    ok: true,
    session,
    host: chosenHost,
    created: true,
    failed_over: false,
    watch: { checked: false, valid: null, detail: "new session created" },
  };
}

export async function recordHostSessionEvent(
  store: HostsStore,
  event: HostSessionEvent,
): Promise<HostSessionEvent> {
  return store.appendSessionEvent(event);
}
