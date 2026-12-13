# Fleet queue D1-only lane event coverage — 2026-12-13

- **Captured:** 2026-12-13T15:09:43.131463Z
- **Source:** live D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`, retained Turso database `fleet-queue`, and checked-in hosted queue implementation
- **Method:** read-only lane-key comparison plus a distinct `(lane_id, kind)` event-reference query; output contains counts only
- **Oracle:** exhaustive finite-set partition test; claimed-event, other-event-only, and no-event classes cover the D1-only set exactly once
- **Runtime path:** `pkgs/fleet/hosted-worker/src/queue.ts` registers an unknown lane before `claimPickOnce`; when no task is returned, `verbClaim` returns without entering `finishClaim`, which writes the `claimed` event

| D1-only lane-key event class | Count |
| --- | ---: |
| D1-only keys | 88 |
| With a `claimed` event reference | 63 |
| With only other event references | 0 |
| With no lane event reference | 25 |

All 25 D1-only keys without a `claimed` event also have no lane-ID reference in any event kind. The checked-in runtime provides a concrete path consistent with this: a claim request can register a lane before task selection, then return no task without writing a `claimed` event. The live row/event snapshot cannot prove that each of the 25 rows was created by that path, because the D1 lane table records no creation source and event history is not a creation audit. This classifies the missing event evidence as compatible with pre-claim registration; it does not claim row-by-row origin or establish table-wide parity/cutover acceptance.

The machine-readable report is [`2026-12-13_fleet-queue-lane-event-coverage.json`](2026-12-13_fleet-queue-lane-event-coverage.json).
