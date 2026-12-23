// #19097: the hosted backstop's custody-state surface. The pure
// module (src/custody.ts) carries the book's four custody words
// verbatim and derives the one state an app may be shown from
// evidence, at the strength of the evidence.
//
// Oracles:
//   book/design/hosting-shapes.md — "Custody vocabulary verbatim. The
//     custody states of research-operations.md — saved / pending /
//     accepted / retained-until — are surfaced to apps verbatim,
//     never paraphrased into vaguer states."
//   book/research/research-operations.md — the client contract table
//     ("What the app may show"): the evidence each state requires and
//     the downgrade at a retention commitment's expiry.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CUSTODY_STATES,
  custodyReport,
  isCustodyState,
  parseCustodyState,
  type CustodyEvidence,
} from "../src/custody.ts";

const NOW = "2026-12-03T00:00:00.000Z";
const LATER = "2027-01-01T00:00:00.000Z";
const EARLIER = "2026-01-01T00:00:00.000Z";

const NONE: CustodyEvidence = {
  committed: false,
  pendingDelivery: false,
  acceptedBy: null,
  retainedUntil: null,
};

test("vocabulary: exactly the book's four words, verbatim", () => {
  assert.deepEqual([...CUSTODY_STATES], ["saved", "pending", "accepted", "retained-until"]);
});

test("parse: the four words parse; paraphrases and vaguer words fail closed", () => {
  for (const word of CUSTODY_STATES) assert.equal(parseCustodyState(word), word);
  for (const word of ["stored", "delivered", "held", "retained", "Saved", " saved", "", "unknown"]) {
    assert.equal(parseCustodyState(word), null, word);
    assert.equal(isCustodyState(word), false, word);
  }
  assert.equal(parseCustodyState(null), null);
  assert.equal(parseCustodyState(undefined), null);
  assert.equal(parseCustodyState(3), null);
});

test("derive: no evidence claims no state", () => {
  assert.equal(custodyReport(NONE, NOW), null);
});

test("derive: a completed commit boundary alone is saved", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true }, NOW), {
    state: "saved",
    accepted_by: null,
    retained_until: null,
  });
});

test("derive: an outstanding durable intent is pending, above saved", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true, pendingDelivery: true }, NOW), {
    state: "pending",
    accepted_by: null,
    retained_until: null,
  });
});

test("derive: acceptance names the accepting peer, above pending", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true, pendingDelivery: true, acceptedBy: "peer-b" }, NOW), {
    state: "accepted",
    accepted_by: "peer-b",
    retained_until: null,
  });
});

test("derive: a live retention commitment is retained-until and names its end, above accepted", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true, acceptedBy: "peer-b", retainedUntil: LATER }, NOW), {
    state: "retained-until",
    accepted_by: null,
    retained_until: LATER,
  });
});

test("derive: at expiry the promise is removed and weaker evidence shows through", () => {
  // research-operations.md: "At expiry, remove the promise."
  assert.deepEqual(custodyReport({ ...NONE, committed: true, acceptedBy: "peer-b", retainedUntil: EARLIER }, NOW), {
    state: "accepted",
    accepted_by: "peer-b",
    retained_until: null,
  });
  assert.deepEqual(custodyReport({ ...NONE, committed: true, retainedUntil: NOW }, NOW), {
    state: "saved",
    accepted_by: null,
    retained_until: null,
  });
});

test("derive: an unparseable commitment time is not valid evidence", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true, retainedUntil: "not-a-time" }, NOW), {
    state: "saved",
    accepted_by: null,
    retained_until: null,
  });
});

test("derive: offset-formatted timestamps compare by epoch ms and unparseable now fails closed", () => {
  // 2026-12-20T12:00:00+02:00 equals 2026-12-20T10:00:00Z, which is before 10:30:00Z.
  assert.deepEqual(
    custodyReport(
      { ...NONE, committed: true, retainedUntil: "2026-12-20T12:00:00+02:00" },
      "2026-12-20T10:30:00.000Z",
    ),
    { state: "saved", accepted_by: null, retained_until: null },
  );
  // Unparseable observation time cannot validate a retention commitment.
  assert.deepEqual(
    custodyReport({ ...NONE, committed: true, retainedUntil: LATER }, "not-a-timestamp"),
    { state: "saved", accepted_by: null, retained_until: null },
  );
});

test("derive: empty or whitespace-only acceptedBy does not claim accepted custody", () => {
  assert.deepEqual(custodyReport({ ...NONE, committed: true, acceptedBy: "" }, NOW), {
    state: "saved",
    accepted_by: null,
    retained_until: null,
  });
  assert.deepEqual(custodyReport({ ...NONE, pendingDelivery: true, acceptedBy: "   " }, NOW), {
    state: "pending",
    accepted_by: null,
    retained_until: null,
  });
});
