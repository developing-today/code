// Exhaustive precedence matrix, whitespace/timestamp fallthrough, and high-volume
// batch derivation tests for custody (Refs #19097, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  CUSTODY_STATES,
  custodyReport,
  isCustodyState,
  parseCustodyState,
  type CustodyEvidence,
  type CustodyState,
} from "../src/custody.ts";

const NOW = "2026-12-26T03:49:00.000Z";
const FUTURE = "2026-12-26T03:49:00.001Z";
const PAST = "2026-12-26T03:48:59.999Z";

test("custodyReport satisfies the full 16-state evidence precedence lattice", () => {
  for (const committed of [false, true]) {
    for (const pendingDelivery of [false, true]) {
      for (const acceptedBy of [null, "peer-alpha"]) {
        for (const retainedUntil of [null, FUTURE]) {
          const evidence: CustodyEvidence = {
            committed,
            pendingDelivery,
            acceptedBy,
            retainedUntil,
          };
          const report = custodyReport(evidence, NOW);

          if (retainedUntil !== null) {
            assert.deepEqual(report, {
              state: "retained-until",
              accepted_by: null,
              retained_until: FUTURE,
            });
          } else if (acceptedBy !== null) {
            assert.deepEqual(report, {
              state: "accepted",
              accepted_by: "peer-alpha",
              retained_until: null,
            });
          } else if (pendingDelivery) {
            assert.deepEqual(report, {
              state: "pending",
              accepted_by: null,
              retained_until: null,
            });
          } else if (committed) {
            assert.deepEqual(report, {
              state: "saved",
              accepted_by: null,
              retained_until: null,
            });
          } else {
            assert.equal(report, null);
          }
        }
      }
    }
  }
});

test("custodyReport falls through on exact expiry, past expiry, unparseable timestamps, and blank peers", () => {
  // Exact boundary (retainedUntil === now) is expired and must fall through.
  assert.deepEqual(
    custodyReport(
      { committed: true, pendingDelivery: true, acceptedBy: "peer-b", retainedUntil: NOW },
      NOW,
    ),
    { state: "accepted", accepted_by: "peer-b", retained_until: null },
  );

  // Past expiry falls through to pending when acceptedBy is whitespace-only.
  for (const blankPeer of ["", "   ", "\t\n"]) {
    assert.deepEqual(
      custodyReport(
        { committed: true, pendingDelivery: true, acceptedBy: blankPeer, retainedUntil: PAST },
        NOW,
      ),
      { state: "pending", accepted_by: null, retained_until: null },
    );
  }

  // Unparseable retainedUntil or unparseable now never throws and falls through cleanly.
  assert.deepEqual(
    custodyReport(
      { committed: true, pendingDelivery: false, acceptedBy: null, retainedUntil: "not-a-timestamp" },
      NOW,
    ),
    { state: "saved", accepted_by: null, retained_until: null },
  );
  assert.deepEqual(
    custodyReport(
      { committed: true, pendingDelivery: false, acceptedBy: null, retainedUntil: FUTURE },
      "invalid-now",
    ),
    { state: "saved", accepted_by: null, retained_until: null },
  );
  assert.equal(
    custodyReport(
      { committed: false, pendingDelivery: false, acceptedBy: "  ", retainedUntil: PAST },
      NOW,
    ),
    null,
  );
});

test("custodyReport derives 10,000 mixed-evidence objects deterministically without mutating inputs", () => {
  const counts: Record<CustodyState | "none", number> = {
    saved: 0,
    pending: 0,
    accepted: 0,
    "retained-until": 0,
    none: 0,
  };

  for (let i = 0; i < 10_000; i++) {
    const bucket = i % 5;
    const evidence: CustodyEvidence = {
      committed: bucket >= 1,
      pendingDelivery: bucket >= 2,
      acceptedBy: bucket >= 3 ? `peer-${i % 17}` : null,
      retainedUntil: bucket === 4 ? FUTURE : bucket === 0 ? PAST : null,
    };
    const snapshot = { ...evidence };
    const report = custodyReport(evidence, NOW);
    assert.deepEqual(evidence, snapshot);

    if (report === null) {
      counts.none++;
    } else {
      assert.equal(isCustodyState(report.state), true);
      assert.equal(parseCustodyState(report.state), report.state);
      assert.ok(CUSTODY_STATES.includes(report.state));
      if (report.state === "retained-until") {
        assert.equal(report.accepted_by, null);
        assert.equal(report.retained_until, FUTURE);
      } else if (report.state === "accepted") {
        assert.equal(report.accepted_by, `peer-${i % 17}`);
        assert.equal(report.retained_until, null);
      } else {
        assert.equal(report.accepted_by, null);
        assert.equal(report.retained_until, null);
      }
      counts[report.state]++;
    }
  }

  assert.deepEqual(counts, {
    none: 2000,
    saved: 2000,
    pending: 2000,
    accepted: 2000,
    "retained-until": 2000,
  });
});
