// Scale, verbatim vocabulary, expiry boundary, and precedence tests for custody
// (Refs #19097, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CUSTODY_STATES,
  custodyReport,
  isCustodyState,
  parseCustodyState,
  type CustodyEvidence,
} from "../src/custody.ts";

test("CUSTODY_STATES and parseCustodyState enforce verbatim wire vocabulary and fail closed on paraphrases", () => {
  assert.deepEqual(CUSTODY_STATES, ["saved", "pending", "accepted", "retained-until"]);
  for (const state of CUSTODY_STATES) {
    assert.equal(isCustodyState(state), true);
    assert.equal(parseCustodyState(state), state);
  }

  const invalid: unknown[] = [
    "",
    "stored",
    "delivered",
    "held",
    "SAVED",
    "Pending",
    "retained_until",
    " saved",
    "saved ",
    null,
    undefined,
    42,
    {},
  ];
  for (const value of invalid) {
    assert.equal(isCustodyState(value), false);
    assert.equal(parseCustodyState(value), null);
  }
});

test("custodyReport enforces retained-until > accepted > pending > saved > null and exact expiry fallthrough", () => {
  const now = "2026-12-24T12:00:00.000Z";
  const future = "2026-12-24T12:00:00.001Z";
  const past = "2026-12-24T11:59:59.999Z";

  const full: CustodyEvidence = {
    committed: true,
    pendingDelivery: true,
    acceptedBy: "peer-eu-1",
    retainedUntil: future,
  };
  assert.deepEqual(custodyReport(full, now), {
    state: "retained-until",
    accepted_by: null,
    retained_until: future,
  });

  // Exact equality (retainedUntil === now) is expired and falls through to accepted.
  assert.deepEqual(custodyReport({ ...full, retainedUntil: now }, now), {
    state: "accepted",
    accepted_by: "peer-eu-1",
    retained_until: null,
  });
  assert.deepEqual(custodyReport({ ...full, retainedUntil: past }, now), {
    state: "accepted",
    accepted_by: "peer-eu-1",
    retained_until: null,
  });

  // Unparseable retention timestamp or observation clock falls through cleanly.
  assert.deepEqual(custodyReport({ ...full, retainedUntil: "not-a-date" }, now), {
    state: "accepted",
    accepted_by: "peer-eu-1",
    retained_until: null,
  });
  assert.deepEqual(custodyReport(full, "not-a-date"), {
    state: "accepted",
    accepted_by: "peer-eu-1",
    retained_until: null,
  });

  // Blank acceptedBy falls through to pending, then saved, then null.
  assert.deepEqual(
    custodyReport({ committed: true, pendingDelivery: true, acceptedBy: "   ", retainedUntil: null }, now),
    { state: "pending", accepted_by: null, retained_until: null },
  );
  assert.deepEqual(
    custodyReport({ committed: true, pendingDelivery: false, acceptedBy: null, retainedUntil: null }, now),
    { state: "saved", accepted_by: null, retained_until: null },
  );
  assert.equal(
    custodyReport({ committed: false, pendingDelivery: false, acceptedBy: null, retainedUntil: null }, now),
    null,
  );
});

test("custodyReport maintains disjoint field invariants across 500 mixed evidence records", () => {
  const now = "2026-12-24T12:00:00.000Z";
  const counts = { "retained-until": 0, accepted: 0, pending: 0, saved: 0, none: 0 };

  for (let i = 0; i < 500; i++) {
    const mod = i % 5;
    const report = custodyReport(
      {
        committed: mod >= 1,
        pendingDelivery: mod >= 2,
        acceptedBy: mod >= 3 ? `peer-${i}` : null,
        retainedUntil: mod === 4 ? "2027-01-01T00:00:00.000Z" : null,
      },
      now,
    );
    if (report === null) {
      counts.none++;
    } else {
      counts[report.state]++;
      if (report.state === "retained-until") {
        assert.equal(report.accepted_by, null);
        assert.ok(report.retained_until !== null);
      } else if (report.state === "accepted") {
        assert.ok(report.accepted_by !== null);
        assert.equal(report.retained_until, null);
      } else {
        assert.equal(report.accepted_by, null);
        assert.equal(report.retained_until, null);
      }
    }
  }

  assert.deepEqual(counts, { "retained-until": 100, accepted: 100, pending: 100, saved: 100, none: 100 });
});
