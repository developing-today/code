# Census — atlas backup-mesh legs (#9093), 2026-12-03

- Lane: 0822-P (delta PRESS, 2026-12-03). Slice of programme #9093.
- Method: every leg read live firsthand via the GitHub REST API on 2026-12-03 (this lane, after a 3/3 passing `gh api rate_limit` gate). States below are as read at census time.

## Leg roster (#13455–#13463 range named on #9093)

| Leg                                                                         | State  | Status labels                              | Updated (UTC)        | Note                                                                                                                                                                                                                        |
| --------------------------------------------------------------------------- | ------ | ------------------------------------------ | -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #13455 platform DBs (fleet-queue, fleet-platform, atlas) → R2 restic deltas | OPEN   | status/in-review, user/review              | 2026-11-30T15:19:44Z | Head leg. Per #9093's 2026-12-02 triage: Class-A restic runner #14247 closed on merged code (PR #14675), but its timers are shipped in the repo and not yet installed on the laptop, so #13455 still has no first snapshot. |
| #13456 general Turso DBs → R2 restic deltas, 14-day rotation                | OPEN   | queue/queued                               | 2026-11-29T16:21:57Z | No movement since 2026-11-29.                                                                                                                                                                                               |
| #13457 mesh replication R2 → laptop + R2 → Google Drive                     | OPEN   | status/blocked, queue/blocked              | 2026-12-02T14:51:39Z | Blocked; downstream of a first R2 snapshot existing.                                                                                                                                                                        |
| #13458 D1 exports → Turso backup home (fleet-queue-backup D1 first)         | OPEN   | status/parked, queue/parked                | 2026-11-30T21:05:09Z | Pilot runbook landed (PR #17641, merged); live-leg follow-on is #17640 per #9093 comments.                                                                                                                                  |
| #13459 laptop-local DBs → Turso backup homes                                | CLOSED | status/parked, queue/parked                | 2026-11-30T21:07:31Z | Closed.                                                                                                                                                                                                                     |
| #13460                                                                      | CLOSED | audit:complete                             | 2026-11-24T02:15:09Z | NOT a mesh leg — docs(fleet-proxy) http.rs read contract (#6583); sits inside the number range by coincidence. Excluded from the leg count.                                                                                 |
| #13461 mesh coverage — embedding/shard stores restore without re-embed      | OPEN   | status/blocked, queue/parked               | 2026-12-02T14:40:50Z | Its stale blocker was corrected by slice #18172 (closed): runner PR #14675 is merged; the real gate is the first mesh snapshot (#13455).                                                                                    |
| #13462 OpenCode session DB backup leg                                       | CLOSED | status:done                                | 2026-11-24T20:18:57Z | Closed done.                                                                                                                                                                                                                |
| #13463 restore-verification rotation + watchdog surface (#1841)             | OPEN   | status/blocked, queue/blocked, user/review | 2026-12-02T11:12:02Z | Blocked; needs real snapshots to verify restores against.                                                                                                                                                                   |

## Count

- True mesh legs in the range: 8 (#13455–#13459, #13461–#13463). Open 6, closed 2.
- The whole open set hangs on one gate: **#13455's first snapshot**, which waits on the laptop install of the already-merged Class-A runner timers (#14247 / PR #14675). That install is laptop machine-state work.
- Wake: when the timers are installed on the laptop and #13455 records a first snapshot, #13461 and #13457 unblock in that order; #13463 follows once snapshots exist to verify.

## Oracle

Leg states, labels, and updated_at values are the live GitHub issue records read this lane on 2026-12-03; the gate chain is #9093's own 2026-12-02 triage comment plus slice #18172's correction on #13461.
