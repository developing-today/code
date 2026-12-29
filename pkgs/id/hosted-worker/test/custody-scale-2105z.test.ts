import assert from "node:assert/strict";
import test from "node:test";
import {
  CUSTODY_STATES,
  custodyReport,
  isCustodyState,
  parseCustodyState,
  type CustodyEvidence,
} from "../src/custody.ts";

test("CUSTODY_STATES enforces verbatim wire vocabulary and fails closed on paraphrases", () => {
  assert.deepEqual([...CUSTODY_STATES], ["saved", "pending", "accepted", "retained-until"]);
  for (const state of CUSTODY_STATES) {
    assert.equal(isCustodyState(state), true);
    assert.equal(parseCustodyState(state), state);
  }
  const rejected: unknown[] = [
    "stored",
    "delivered",
    "held",
    "SAVED",
    " retained-until",
    "pending ",
    "",
    null,
    undefined,
    123,
    {},
  ];
  for (const value of rejected) {
    assert.equal(isCustodyState(value), false);
    assert.equal(parseCustodyState(value), null);
  }
});

test("custodyReport obeys strict precedence ladder and expiry fallback boundaries", () => {
  const now = "2026-12-25T21:05:00.000Z";
  const future = "2026-12-26T00:00:00.000Z";
  const past = "2026-12-25T21:04:59.999Z";

  const full: CustodyEvidence = {
    committed: true,
    pendingDelivery: true,
    acceptedBy: "peer-alpha",
    retainedUntil: future,
  };
  assert.deepEqual(custodyReport(full, now), {
    state: "retained-until",
    accepted_by: null,
    retained_until: future,
  });

  // Exact expiry (retainedMs === nowMs) and past expiry fall through to accepted.
  assert.deepEqual(custodyReport({ ...full, retainedUntil: now }, now), {
    state: "accepted",
    accepted_by: "peer-alpha",
    retained_until: null,
  });
  assert.deepEqual(custodyReport({ ...full, retainedUntil: past }, now), {
    state: "accepted",
    accepted_by: "peer-alpha",
    retained_until: null,
  });

  // Unparseable retention timestamp or unparseable now falls through to accepted.
  assert.deepEqual(custodyReport({ ...full, retainedUntil: "not-an-iso-date" }, now), {
    state: "accepted",
    accepted_by: "peer-alpha",
    retained_until: null,
  });
  assert.deepEqual(custodyReport(full, "invalid-now"), {
    state: "accepted",
    accepted_by: "peer-alpha",
    retained_until: null,
  });

  // Whitespace-only acceptedBy falls through to pending -> saved -> null.
  assert.deepEqual(custodyReport({ ...full, retainedUntil: null, acceptedBy: "   " }, now), {
    state: "pending",
    accepted_by: null,
    retained_until: null,
  });
  assert.deepEqual(
    custodyReport({ committed: true, pendingDelivery: false, acceptedBy: null, retainedUntil: null }, now),
    { state: "saved", accepted_by: null, retained_until: null },
  );
  assert.equal(
    custodyReport({ committed: false, pendingDelivery: false, acceptedBy: null, retainedUntil: null }, now),
    null,
  );
});

test("custodyReport scales deterministically across 5,000 mixed custody evidence snapshots", () => {
  const now = "2026-12-25T21:05:00.000Z";
  const counts = { "retained-until": 0, accepted: 0, pending: 0, saved: 0, none: 0 };

  for (let i = 0; i < 5_000; i++) {
    const bucket = i % 5;
    const evidence: CustodyEvidence = {
      committed: bucket <= 3,
      pendingDelivery: bucket <= 2,
      acceptedBy: bucket <= 1 ? `peer-${i}` : null,
      retainedUntil: bucket === 0 ? "2026-12-26T21:05:00.000Z" : null,
    };
    const report = custodyReport(evidence, now);
    if (report === null) {
      counts.none++;
    } else {
      counts[report.state]++;
    }
  }

  assert.deepEqual(counts, {
    "retained-until": 1_000,
    accepted: 1_000,
    pending: 1_000,
    saved: 1_000,
    none: 1_000,
  });
});
