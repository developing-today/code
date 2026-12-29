# Fleet queue D1-only lane event coverage — 2026-12-13

- **Captured:** 2026-12-13T15:16:33.522694Z
- **Source:** live D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`, retained Turso database `fleet-queue`, and checked-in hosted queue implementation
- **Method:** read-only lane-key comparison plus a distinct `(lane_id, kind)` event-reference query; output contains counts only
- **Oracle:** exhaustive finite-set partition test; claimed-event, other-event-only, and no-event classes cover the D1-only set exactly once
- **Runtime paths:** `pkgs/fleet/hosted-worker/src/queue.ts` registers an unknown lane before `claimPickOnce`; a no-result return bypasses `finishClaim`, which writes the `claimed` event. The same file prunes old events (`events-prune`, default 30 days) and logs only an `events_pruned` marker.

| D1-only lane-key event class     | Count |
| -------------------------------- | ----: |
| D1-only keys                     |    88 |
| With a `claimed` event reference |    63 |
| With only other event references |     0 |
| With no lane event reference     |    25 |

All 25 D1-only keys without a `claimed` event also have no lane-ID reference in any event kind. A claim request can register a lane before task selection, then return no task without writing a `claimed` event. Separately, the live prune receipts reported in [PR #25077](https://github.com/developing-today/code/pull/25077) show that old D1 events are removed under a 30-day retention policy. Either path can leave a lane with no event reference. The D1 lane table records no creation source, and event history is not a creation audit, so this snapshot cannot distinguish those causes for individual rows. It does not establish table-wide parity or cutover acceptance.

The machine-readable report is [`2026-12-13_fleet-queue-lane-event-coverage.json`](2026-12-13_fleet-queue-lane-event-coverage.json).
