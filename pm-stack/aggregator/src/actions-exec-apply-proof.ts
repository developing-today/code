// Actions-exec apply proof verifier — S5 of #14043 (design
// doc/2026-11-24_design_pm14043_answer_writeback.md §§6–7).
//
// S5's done check has two legs that a seat can measure without Drew's
// phone: (1) the *deployed* aggregator runs the S4 applier (since
// 2026-12-04 the active amd package has been the S3-only build), and
// (2) the applier ledger holds an `applied` row for the answer under
// proof. The tier-3 extension and the phone tap are the live part and
// stay a hands item; this module only decides whether the machine legs
// are ready for that tap, and names every unmet leg.
//
// Verdicts are read off artifacts, never inferred:
//   fresh          the deployed source carries the applier, every S4
//                  marker and the server wiring call
//   s3-only-drift  the applier exists but an S4 marker or the wiring
//                  call is missing (today's amd package, verified on
//                  #14043 2026-12-05 and 2026-12-10)
//   absent         no applier in the deployed source at all
//
// Ledger states follow §3: only `applied` proves the answer landed;
// `superseded` and `rejected` are legitimate non-landings and `failed`
// is a retry in progress. A proof run on a non-applied row is refused
// with that state named, so a superseded tap is never reported as S5.

import type { ApplyRecord, ApplyState } from "./actions-exec-apply.ts";

/** S4 additions to the applier (present in main's
 *  `src/actions-exec-apply.ts`, absent from the S3-only build).
 *  `startActionsExecApplier` is the aggregator wiring call in
 *  `src/server.ts`; it is checked because an unstarted applier applies
 *  nothing even when the code is present. */
export const S4_APPLIER_MARKERS = [
  "applyRetryDelayMs",
  "alertRaisedAt",
  "buildApplyFailureIncident",
  "startActionsExecApplier",
] as const;

export type DeployedApplierStatus = "fresh" | "s3-only-drift" | "absent";

export interface DeployedApplierCheck {
  status: DeployedApplierStatus;
  missingMarkers: string[];
}

export function classifyDeployedApplier(source: string | null): DeployedApplierCheck {
  const text = source ?? "";
  if (!text.includes("runApplierTick")) return { status: "absent", missingMarkers: [] };
  const missing = S4_APPLIER_MARKERS.filter((marker) => !text.includes(marker));
  return missing.length === 0
    ? { status: "fresh", missingMarkers: [] }
    : { status: "s3-only-drift", missingMarkers: missing };
}

export interface ProofLedgerCheck {
  answerId: string;
  row: ApplyRecord | null;
  applied: boolean;
  /** Why a non-applied row is not a pass (§3 terminal outcomes). */
  reason?: string;
  /** The ledger file itself was absent: the applier has written nothing
   *  yet. Absent is "no rows", not an error; a corrupt ledger still is. */
  absent?: boolean;
  /** Row counts by state, over the whole ledger. */
  states: Partial<Record<ApplyState, number>>;
}

export function checkProofLedger(
  rows: ApplyRecord[],
  answerId: string,
  opts: { absent?: boolean } = {},
): ProofLedgerCheck {
  const states: Partial<Record<ApplyState, number>> = {};
  for (const r of rows) states[r.state] = (states[r.state] ?? 0) + 1;
  // Last write wins: the ledger appends a row per attempt of the same
  // answer, so the newest record for the answer is its current state.
  const row = [...rows].reverse().find((r) => r.answerId === answerId) ?? null;
  if (!row) {
    return {
      answerId,
      row: null,
      applied: false,
      reason: opts.absent ? "no ledger file yet: the applier has written no row" : "no ledger row for this answer",
      absent: opts.absent,
      states,
    };
  }
  if (row.state === "applied") return { answerId, row, applied: true, states };
  const reason =
    row.state === "superseded"
      ? "superseded: the answer did not land (settled / silence-approved / double tap)"
      : row.state === "rejected"
        ? "rejected: the broker refused the answer"
        : row.state === "failed"
          ? `failed: retry in progress (attempts=${row.attempts ?? 0})`
          : "pending: the applier has not reached the broker yet";
  return { answerId, row, applied: false, reason, states };
}

export type ProofLegName = "deployed-applier-s4" | "ledger-applied";

export interface ProofVerdict {
  ready: boolean;
  /** 0 ready; 3 gate unmet (the script's own usage code is 2). */
  exitCode: number;
  unmet: ProofLegName[];
  deployed: DeployedApplierCheck;
  ledger: ProofLedgerCheck;
}

export function proofVerdict(input: {
  deployed: DeployedApplierCheck;
  ledger: ProofLedgerCheck;
  answerId: string;
}): ProofVerdict {
  const unmet: ProofLegName[] = [];
  if (input.deployed.status !== "fresh") unmet.push("deployed-applier-s4");
  if (!input.ledger.applied) unmet.push("ledger-applied");
  return {
    ready: unmet.length === 0,
    exitCode: unmet.length === 0 ? 0 : 3,
    unmet,
    deployed: input.deployed,
    ledger: input.ledger,
  };
}
