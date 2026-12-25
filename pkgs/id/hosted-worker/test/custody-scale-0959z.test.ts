import assert from "node:assert/strict";
import test from "node:test";
import {
  CUSTODY_STATES,
  custodyReport,
  isCustodyState,
  parseCustodyState,
} from "../src/custody.ts";

test("custody vocabulary fails closed on paraphrases and non-strings", () => {
  assert.deepEqual([...CUSTODY_STATES], ["saved", "pending", "accepted", "retained-until"]);
  for (const state of CUSTODY_STATES) {
    assert.equal(isCustodyState(state), true);
    assert.equal(parseCustodyState(state), state);
  }
  for (const bad of ["stored", "delivered", "held", "SAVED", "", null, undefined, 42, {}]) {
    assert.equal(isCustodyState(bad), false);
    assert.equal(parseCustodyState(bad), null);
  }
});

test("custodyReport enforces retained-until > accepted > pending > saved > null precedence", () => {
  const now = "2026-12-25T10:00:00Z";
  assert.deepEqual(
    custodyReport(
      {
        committed: true,
        pendingDelivery: true,
        acceptedBy: "peer-a",
        retainedUntil: "2026-12-26T00:00:00Z",
      },
      now,
    ),
    { state: "retained-until", accepted_by: null, retained_until: "2026-12-26T00:00:00Z" },
  );

  // Expired or equal retention falls through to accepted.
  assert.deepEqual(
    custodyReport(
      {
        committed: true,
        pendingDelivery: true,
        acceptedBy: "peer-a",
        retainedUntil: now,
      },
      now,
    ),
    { state: "accepted", accepted_by: "peer-a", retained_until: null },
  );

  // Unparseable retention or whitespace acceptedBy falls through to pending.
  assert.deepEqual(
    custodyReport(
      {
        committed: true,
        pendingDelivery: true,
        acceptedBy: "   ",
        retainedUntil: "not-a-timestamp",
      },
      now,
    ),
    { state: "pending", accepted_by: null, retained_until: null },
  );

  assert.deepEqual(
    custodyReport(
      { committed: true, pendingDelivery: false, acceptedBy: null, retainedUntil: null },
      now,
    ),
    { state: "saved", accepted_by: null, retained_until: null },
  );

  assert.equal(
    custodyReport(
      { committed: false, pendingDelivery: false, acceptedBy: null, retainedUntil: null },
      now,
    ),
    null,
  );
});

test("custodyReport handles 5000 sequential evaluations deterministically", () => {
  const now = "2026-12-25T10:00:00Z";
  let retainedCount = 0;
  let acceptedCount = 0;
  let pendingCount = 0;
  let savedCount = 0;
  for (let i = 0; i < 5000; i++) {
    const mod = i % 4;
    const report = custodyReport(
      {
        committed: true,
        pendingDelivery: mod >= 1,
        acceptedBy: mod >= 2 ? `peer-${i}` : null,
        retainedUntil: mod === 3 ? "2026-12-27T00:00:00Z" : null,
      },
      now,
    );
    assert.ok(report !== null);
    if (report.state === "retained-until") retainedCount++;
    else if (report.state === "accepted") acceptedCount++;
    else if (report.state === "pending") pendingCount++;
    else if (report.state === "saved") savedCount++;
  }
  assert.equal(retainedCount, 1250);
  assert.equal(acceptedCount, 1250);
  assert.equal(pendingCount, 1250);
  assert.equal(savedCount, 1250);
});
