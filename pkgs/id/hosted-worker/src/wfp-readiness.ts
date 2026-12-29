// What Workers for Platforms would cost at today's traffic, and whether
// the turn-on signal holds (#30203). Drew's Dec 24 call keeps the
// dispatch namespace off until the value is clear or there are more
// users; this turns the record's "when to turn it on" test
// (doc/2026-12-24T22-20-00Z_design_hosted_workers_for_platforms_value/)
// into a number the daily meter pass writes, so the decision can be
// made from data rather than a guess.
//
// Content-free: a count of tenants and a request total, nothing about
// any one tenant.

/** Cloudflare's Workers for Platforms pricing, read Dec 24, 2026. */
export const WFP_PRICING = {
  baseUsdPerMonth: 25,
  includedRequestsPerMonth: 20_000_000,
  usdPerMillionRequests: 0.3,
  includedScripts: 1_000,
  usdPerScript: 0.02,
} as const;

/** The record's first signal: at this many active tenants the base
 * price is a dollar a tenant or less. The record says paying tenants;
 * the meter pass cannot tell who pays, so it counts tenants that made
 * requests, which is an upper bound. */
export const WFP_ACTIVE_TENANT_SIGNAL = 25;

export const WFP_READINESS_NAME = "wfp_readiness";

export interface WfpReadiness {
  v: 1;
  day: string;
  /** Bindings the pass rolled up. */
  tenants: number;
  /** Of those, bindings whose request count rose since their last rollup. */
  active_tenants: number;
  /** Bindings with no earlier rollup to compare against. */
  first_seen: number;
  /** Requests a day across the active tenants, from the rollup deltas. */
  daily_requests: number;
  projected_monthly_requests: number;
  /** Requests and scripts only: CPU time is not metered per tenant yet. */
  projected_monthly_usd: number;
  signal_met: boolean;
}

export interface MeterPassTally {
  tenants: number;
  active: number;
  firstSeen: number;
  dailyRequests: number;
}

const DAY_MS = 86_400_000;

/** Requests a day one binding made between its previous rollup and
 * this one, or null when there is nothing to compare: no earlier
 * rollup, one from the same day, or a counter that went backwards (a
 * migrated binding starts its counter again). */
export function dailyRequestDelta(
  previous: { day?: unknown; requests?: unknown } | null,
  day: string,
  requests: number,
): number | null {
  if (previous === null || typeof previous.day !== "string" || typeof previous.requests !== "number") return null;
  const days = (Date.parse(`${day}T00:00:00Z`) - Date.parse(`${previous.day}T00:00:00Z`)) / DAY_MS;
  if (!Number.isFinite(days) || days < 1) return null;
  const delta = requests - previous.requests;
  if (!Number.isFinite(delta) || delta < 0) return null;
  return delta / days;
}

/** Parse a stored rollup row's JSON, or null for none or a bad one. */
export function parsePreviousRollup(value: unknown): { day?: unknown; requests?: unknown } | null {
  if (typeof value !== "string" || value === "") return null;
  try {
    const parsed = JSON.parse(value) as unknown;
    return typeof parsed === "object" && parsed !== null ? (parsed as { day?: unknown; requests?: unknown }) : null;
  } catch {
    return null;
  }
}

/** The month's projected bill at this day's traffic: the base, request
 * overage, and one script per active tenant past the included scripts. */
export function wfpReadiness(day: string, tally: MeterPassTally): WfpReadiness {
  const monthlyRequests = Math.round(tally.dailyRequests * 30);
  const requestOverage = Math.max(0, monthlyRequests - WFP_PRICING.includedRequestsPerMonth);
  const scriptOverage = Math.max(0, tally.active - WFP_PRICING.includedScripts);
  const usd =
    WFP_PRICING.baseUsdPerMonth +
    (requestOverage / 1_000_000) * WFP_PRICING.usdPerMillionRequests +
    scriptOverage * WFP_PRICING.usdPerScript;
  return {
    v: 1,
    day,
    tenants: tally.tenants,
    active_tenants: tally.active,
    first_seen: tally.firstSeen,
    daily_requests: Math.round(tally.dailyRequests),
    projected_monthly_requests: monthlyRequests,
    projected_monthly_usd: Math.round(usd * 100) / 100,
    signal_met: tally.active >= WFP_ACTIVE_TENANT_SIGNAL,
  };
}
