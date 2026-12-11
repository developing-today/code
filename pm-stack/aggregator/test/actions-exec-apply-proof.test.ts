// Oracle: #14043 design of record §6 (S5 done check — "the applier's
// ledger row at `applied`") and §3 (the terminal-outcome table: only
// `applied` proves the answer landed; `superseded` / `rejected` are
// legitimate non-landings and `failed` is a retry in progress).
// The deployed-source fixtures differ only in the S4 markers that exist
// on main at `pm-stack/aggregator/src/actions-exec-apply.ts` (S4 added
// `applyRetryDelayMs`, `alertRaisedAt`, `buildApplyFailureIncident`),
// plus the aggregator wiring call `startActionsExecApplier` in server.ts.
// So the classifier verdicts are checked against the real code shape,
// not an invented one.
import { describe, expect, test } from "bun:test";
import {
  S4_APPLIER_MARKERS,
  classifyDeployedApplier,
  checkProofLedger,
  proofVerdict,
} from "../src/actions-exec-apply-proof.ts";
import type { ApplyRecord } from "../src/actions-exec-apply.ts";

const APPLIER_BODY = `
export function runApplierTick(deps: ApplierDeps): Promise<ApplierTickResult> {}
`;

// The S3-only build that has been deployed on amd since 2026-12-04
// (verified on #14043 comment 2026-12-05 and again 2026-12-10): the
// applier exists, the S4 retry/alert fields do not.
const S3_ONLY = APPLIER_BODY;

const S4_FRESH = `${APPLIER_BODY}
export function buildApplyFailureIncident(rec, err) { return { alertRaisedAt: rec.nextRetryAt }; }
export function applyRetryDelayMs(attempts: number) { return attempts; }
`;

const WIRED = `${S4_FRESH}
startActionsExecApplier({ needsDrewFile, applyFile });
`;

const row = (over: Partial<ApplyRecord>): ApplyRecord => ({
  answerId: "actions-exec-ext:h1:1@2026-12-11T05:00:00Z",
  ledgerId: "actions-exec-ext:h1:1",
  handle: "h1",
  approve: true,
  answeredAt: "2026-12-11T05:00:00Z",
  state: "applied",
  updatedAt: "2026-12-11T05:00:01Z",
  ...over,
});

describe("deployed applier classification (#14043 S5)", () => {
  test("a deployed build carrying all S4 markers and the wiring reads fresh", () => {
    const c = classifyDeployedApplier(WIRED);
    expect(c.status).toBe("fresh");
    expect(c.missingMarkers).toEqual([]);
  });

  test("the S3-only deployed build reads s3-only-drift and names what is missing", () => {
    const c = classifyDeployedApplier(S3_ONLY);
    expect(c.status).toBe("s3-only-drift");
    // Every S4 marker is missing, and the reason is legible.
    expect(c.missingMarkers.sort()).toEqual([...S4_APPLIER_MARKERS].sort());
  });

  test("an S4 applier binary that the server does not start is drift too", () => {
    const c = classifyDeployedApplier(S4_FRESH);
    expect(c.status).toBe("s3-only-drift");
    expect(c.missingMarkers).toContain("startActionsExecApplier");
  });

  test("absent source (unreadable package) is absent, never a pass", () => {
    expect(classifyDeployedApplier(null).status).toBe("absent");
    expect(classifyDeployedApplier("").status).toBe("absent");
    expect(classifyDeployedApplier("export const other = 1;").status).toBe("absent");
  });
});

describe("ledger row check (#14043 §3 terminal outcomes)", () => {
  test("an applied row is the only pass", () => {
    const c = checkProofLedger([row({})], "actions-exec-ext:h1:1@2026-12-11T05:00:00Z");
    expect(c.applied).toBe(true);
    expect(c.row?.state).toBe("applied");
  });

  test("a superseded row is a legitimate non-landing, not a pass", () => {
    const id = "actions-exec-ext:h1:1@2026-12-11T05:00:00Z";
    const c = checkProofLedger([row({ state: "superseded" })], id);
    expect(c.applied).toBe(false);
    expect(c.reason).toMatch(/superseded/);
  });

  test("a failed row is a retry in progress, not a pass", () => {
    const id = "actions-exec-ext:h1:1@2026-12-11T05:00:00Z";
    const c = checkProofLedger([row({ state: "failed", attempts: 2 })], id);
    expect(c.applied).toBe(false);
    expect(c.reason).toMatch(/failed/);
  });

  test("no row for the answer is reported as absent, with row counts by state", () => {
    const c = checkProofLedger([row({ answerId: "other" })], "missing-id");
    expect(c.applied).toBe(false);
    expect(c.row).toBeNull();
    expect(c.states).toEqual({ applied: 1 });
  });

  test("an absent ledger file reads as no rows yet, distinct from a missing row", () => {
    const c = checkProofLedger([], "missing-id", { absent: true });
    expect(c.applied).toBe(false);
    expect(c.absent).toBe(true);
    expect(c.reason).toMatch(/no ledger file yet/);
  });
});

describe("proof verdict (#14043 S5 done check)", () => {
  const target = "actions-exec-ext:h1:1@2026-12-11T05:00:00Z";

  test("today's deployment (S3-only) is NOT ready and names both unmet legs", () => {
    const v = proofVerdict({
      deployed: classifyDeployedApplier(S3_ONLY),
      ledger: checkProofLedger([], target),
      answerId: target,
    });
    expect(v.ready).toBe(false);
    expect(v.exitCode).toBe(3);
    expect(v.unmet).toEqual(["deployed-applier-s4", "ledger-applied"]);
  });

  test("fresh deployment without an applied ledger row is still not ready", () => {
    const v = proofVerdict({
      deployed: classifyDeployedApplier(WIRED),
      ledger: checkProofLedger([], target),
      answerId: target,
    });
    expect(v.ready).toBe(false);
    expect(v.unmet).toEqual(["ledger-applied"]);
  });

  test("fresh deployment plus an applied row is the proof the issue asks for", () => {
    const v = proofVerdict({
      deployed: classifyDeployedApplier(WIRED),
      ledger: checkProofLedger([row({})], target),
      answerId: target,
    });
    expect(v.ready).toBe(true);
    expect(v.exitCode).toBe(0);
    expect(v.unmet).toEqual([]);
  });
});
