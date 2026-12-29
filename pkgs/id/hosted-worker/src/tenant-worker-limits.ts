// Per-request limits for tenant Worker scripts (#30975).
//
// Workers for Platforms bills CPU past the included allowance per
// million CPU ms, and an unlimited dispatch lets one tenant's request
// spend as much as the platform allows. The front door passes these
// as custom limits on every dispatch, so each tenant request has a
// known worst-case cost. Unset means no limits, as before.

import { FailClosed } from "./routing.ts";

export interface TenantWorkerLimits {
  cpuMs?: number;
  subRequests?: number;
}

/** The largest CPU limit accepted, in milliseconds: five minutes, the
 * most a Workers request may run for. */
export const TENANT_WORKER_CPU_MS_MAX = 300_000;
/** The largest subrequest limit accepted. */
export const TENANT_WORKER_SUBREQUESTS_MAX = 10_000;

function bounded(value: unknown, max: number, name: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1 || value > max) {
    throw new FailClosed(
      503,
      "tenant_worker_limits_invalid",
      `TENANT_WORKER_LIMITS.${name} must be a whole number from 1 to ${max}; failing closed`,
    );
  }
  return value;
}

/** Parse the `TENANT_WORKER_LIMITS` deploy setting. Null when unset or
 * empty; a malformed value fails closed rather than dispatching
 * unlimited. */
export function parseTenantWorkerLimits(raw: string | undefined | null): TenantWorkerLimits | null {
  if (raw === undefined || raw === null || raw.trim() === "") return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw new FailClosed(503, "tenant_worker_limits_invalid", "TENANT_WORKER_LIMITS is not JSON; failing closed");
  }
  if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new FailClosed(503, "tenant_worker_limits_invalid", "TENANT_WORKER_LIMITS must be an object; failing closed");
  }
  const record = parsed as Record<string, unknown>;
  for (const key of Object.keys(record)) {
    if (key !== "cpuMs" && key !== "subRequests") {
      throw new FailClosed(
        503,
        "tenant_worker_limits_invalid",
        `TENANT_WORKER_LIMITS has an unknown key ${JSON.stringify(key)}; failing closed`,
      );
    }
  }
  const limits: TenantWorkerLimits = {};
  if (record.cpuMs !== undefined) limits.cpuMs = bounded(record.cpuMs, TENANT_WORKER_CPU_MS_MAX, "cpuMs");
  if (record.subRequests !== undefined) {
    limits.subRequests = bounded(record.subRequests, TENANT_WORKER_SUBREQUESTS_MAX, "subRequests");
  }
  return Object.keys(limits).length === 0 ? null : limits;
}

/** How long a client should wait after a tenant script failed. */
export const TENANT_WORKER_RETRY_AFTER_SECONDS = 5;
