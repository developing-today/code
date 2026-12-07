// The wake evaluation for pm-dispatch-hosted (#16850, wake-decision
// slice; design recorded on the issue by lane 2137-C, 2026-12-01).
//
// pm-dispatch has no periodic scheduler in pm-stack/dispatch to port
// literally — that programme is request-driven and its sessions arm
// is the exempt unit. What the laptop solely owned, and what stops
// when it stops, is the scheduling authority over the shared dispatch
// state: the decision, made on the wake cadence, of what dispatch
// work is due. That authority is what this module evaluates, in the
// single-driver shape the fleet ratified for the conductor (#16851).
//
// The evaluation is a pure function of the store's non-terminal job
// rows and the tick time, so it is testable without a store:
//
//   status `queued`     -> dispatch-due. The #6598 failure shape: a
//                          submit whose workflow dispatch never
//                          completed leaves the row queued with its
//                          target repo recorded — due work, waiting
//                          for an execution arm to act on it.
//   status `dispatched` -> stale when un-updated past the bound: the
//   or `running`           workflow never picked the job up, or a
//                          cancelled run left the row `running` (the
//                          store book records that a cancelled run
//                          may honestly do exactly that). Flagged,
//                          never rewritten — the row belongs to its
//                          writers (the dispatch-test client and the
//                          generic workflow), not to this plane.
//   anything else       -> no decision. Terminal rows (the workflow
//                          writes the terminal status itself) and
//                          unrecognized statuses are never decided.
//
// The hosted plane records and tracks; it does not launch. Acting on
// a dispatch-due decision stays with the execution arms (Actions
// exec is already hosted; OpenCode-server sessions are the exempt
// unit) — #16850 scope item 2.
import type { Job } from "./jobs.ts";

/** Job statuses the evaluation reads; every other status is terminal-or-other and never decided. */
export const ACTIVE_STATUSES = ["queued", "dispatched", "running"] as const;

/** A dispatched/running row un-updated longer than this is stale. Two hours: far past any healthy workflow pickup, short enough to surface a stranded row the same day. */
export const STALE_AFTER_MS = 2 * 60 * 60 * 1000;

/** Per-status read cap for one tick; a capped tick records the cap in its cycle notes rather than pretending completeness. */
export const MAX_EVALUATED_PER_STATUS = 200;

export type WakeDecisionKind = "dispatch-due" | "stale";

export interface WakeDecision {
  job_id: string;
  status: string;
  decision: WakeDecisionKind;
}

export interface WakeEvaluation {
  /** Non-terminal rows read this tick (the three active statuses). */
  evaluated: number;
  dispatch_due: number;
  stale: number;
  decisions: WakeDecision[];
  /** True when any per-status read hit MAX_EVALUATED_PER_STATUS. */
  capped: boolean;
}

function rowAgeMs(job: Job, nowMs: number): number | null {
  const stamp = job.updated_at ?? job.created_at;
  if (!stamp) return null;
  const t = Date.parse(stamp);
  return Number.isNaN(t) ? null : nowMs - t;
}

/**
 * Classify one tick's active rows.
 * Oracle (the invariants the tests pin): every `queued` row yields
 * exactly one dispatch-due decision; a `dispatched`/`running` row
 * yields a stale decision iff its age is provably past the bound;
 * no other row yields a decision; the same inputs always yield the
 * same decisions in the same (input) order.
 */
export function evaluateWake(jobs: Job[], nowIso: string, staleAfterMs: number = STALE_AFTER_MS): WakeEvaluation {
  const nowMs = Date.parse(nowIso);
  const decisions: WakeDecision[] = [];
  let dispatchDue = 0;
  let stale = 0;
  for (const job of jobs) {
    if (job.status === "queued") {
      decisions.push({ job_id: job.id, status: job.status, decision: "dispatch-due" });
      dispatchDue++;
    } else if (job.status === "dispatched" || job.status === "running") {
      const age = rowAgeMs(job, nowMs);
      if (age !== null && age > staleAfterMs) {
        decisions.push({ job_id: job.id, status: job.status, decision: "stale" });
        stale++;
      }
    }
  }
  return {
    evaluated: jobs.length,
    dispatch_due: dispatchDue,
    stale,
    decisions,
    capped: false, // the caller, who owns the reads, sets this
  };
}

/** The single-driver lease row (dispatch_driver singleton, id = 1), returned as stored. */
export interface DriverRow {
  id: number;
  driver: string | null;
  lease_until: string | null;
  claimed_at?: string | null;
  heartbeat_at?: string | null;
  [key: string]: unknown;
}

/**
 * Who holds the driver lease at `nowIso`, per the handover rule (the
 * conductor rule, #16851): the row's driver while its lease is
 * current; nobody when the row is absent, the driver is empty, or
 * the lease has lapsed.
 * Oracle: a lapsed or absent lease never names a holder.
 */
export function leaseHolder(row: DriverRow | null, nowIso: string): string | null {
  if (!row || !row.driver || !row.lease_until) return null;
  return row.lease_until > nowIso ? row.driver : null;
}

/** lease_until for a claim at `nowIso` by a driver on a `cadenceMinutes` cycle: now + 2x cadence. */
export function leaseUntilIso(nowIso: string, cadenceMinutes: number): string {
  return new Date(Date.parse(nowIso) + 2 * cadenceMinutes * 60_000).toISOString();
}

/** One recorded wake cycle (dispatch_wake_cycles): a held tick's evaluation, or a fallback driver's own record via POST /cycles. */
export interface WakeCycleRow {
  cycle_id: string;
  driver: string;
  started_at: string;
  finished_at: string | null;
  evaluated: number | null;
  dispatch_due: number | null;
  stale: number | null;
  decisions: string | null;
  notes: string | null;
  [key: string]: unknown;
}
