# The database-down drill: the queue replica

The queue client holds a local coordination replica (`#8583`): when the
broker's database leg is down, claim / heartbeat / checkpoint serve
through the replica instead of failing, and on recovery the replica's
local claims reconcile against the broker. The drill is the acceptance
proof of that design — the database is made unreachable mid-shift,
lanes keep working against the replica, and on restoration sync
completes with **zero lost claims** and any partition double-claims
**reported, never silently merged**.

This chapter is the drill's runbook: the rehearsal that runs anywhere,
then the deployed drill that needs a scheduled window.

## The mechanism in brief

- Each client holds a durable SQLite replica at
  `~/.local/state/fleet/coordination-replica.sqlite3` (override:
  `FLEET_QUEUE_REPLICA_PATH`; disable: `FLEET_QUEUE_REPLICA=off`). It
  holds coordination only — task ids, priorities, leases — never
  payloads, so it passes the wipe test by construction: delete the
  file and the cloud re-derives everything.
- A broker-served path refreshes the replica's snapshot from the
  broker's rich `/list` rows (queued + parked), so discovery stays
  warm without a broker round trip per verb.
- When a claim / heartbeat / checkpoint broker call fails, the client
  serves the verb through the replica for the shapes the replica can
  honor (an unscoped pick, or a single by-id claim). The output
  carries `via: local-replica` and a mode line reporting
  `db-degraded` / `local-replica` — a route no verb took is never
  reported.
- On the next broker-served verb after recovery, the client attaches
  a `replica_sync` report: local claims the broker already honors are
  synced, unheld claims are replayed through claim-by-id, claims the
  broker holds for a different (worker, lane) are reported as
  double-claims and never replayed over, and a claim that did not
  survive is reported lost. `zero_lost` in the report is the drill's
  headline number.

## The rehearsal (no window needed)

The full partition cycle is rehearsed by an executable test at the
client seam — population from rich rows, two lanes claiming through
their replicas, a broker-side racer, a client restart mid-partition,
and reconciliation with the drill bar asserted:

```sh
cd pkgs/fleet
cargo test -p fleet-queue --lib --features client drill_partition_cycle
```

`client::replica::tests::drill_partition_cycle_zero_lost_and_every_double_claim_reported`
is the rehearsal of record. Run it (and the surrounding `replica`
selection) before scheduling the deployed drill; a red rehearsal
means the deployed drill does not get scheduled.

## The deployed drill

### Prerequisites

- Broker and every participating client on a build carrying the
  replica serving half (`#16874` items 1–3, PR #16912) or later.
- At least two participating lanes on separate clients, replicas
  enabled, snapshots warm: each client has run a broker-served verb
  recently enough that its replica file exists and is fresh.
- A scratch set of drill tasks seeded on the queue, ids recorded.
  During the window, lanes claim **by id** (a queue-scoped pick is
  deliberately not replica-servable; the id names the task exactly).
- A scheduled window, agreed with the operator of the deployed
  broker, in which the broker's database leg may be severed. This is
  a production operation: real claims in flight outside the drill set
  will also route to replicas, which is the point — but the window is
  a human scheduling decision, never a lane's.

### Procedure

1. **Baseline.** Each participating client runs a normal claim /
   heartbeat against the broker and confirms the mode line reports
   the broker route. Record each replica file's path and mtime.
2. **Sever.** Make the broker's database leg unreachable (the
   deployed topology's switch: pause the broker host's egress to the
   database endpoint, or stop the database leg's process — the
   broker process itself stays up; its `/healthz` liveness probe
   still answers, which proves liveness, not readiness).
3. **Work the partition.** Each lane claims its drill tasks by id,
   heartbeats, and checkpoints. Every served output must show
   `via: local-replica` and the `db-degraded` / `local-replica` mode
   line. If the drill wants a double-claim, two lanes claim the same
   drill task id from their own replicas — neither can see the
   other's claim, which is exactly the partition semantics being
   proven.
4. **Restart one client** mid-window and confirm its local claims
   survive (the replica is a durable file, not process state).
5. **Restore.** Re-enable the database leg. Each client runs one
   broker-served verb; the output's `replica_sync` report is the
   drill's evidence — save every participating client's report
   verbatim.
6. **Account.** Across all reports: every local claim made during
   the window appears as synced or as a reported double-claim;
   `lost_claims` is empty on every report (`zero_lost: true`); each
   double-claimed task ends with exactly one broker-side holder, and
   the report names both holders.

### Pass / fail

- **Pass:** step 6 accounts cleanly — zero lost claims, every
  double-claim reported with both holders, no claim silently merged,
  and every partition serve honestly reported its replica route.
- **Fail:** any lost claim, any double-claim discovered outside the
  reports, any verb that errored instead of serving during the
  window, or a mode line that claimed a route the verb did not take.
- **Abort:** restore the database leg immediately on any sign the
  broker itself (not just its database leg) is unhealthy, or on any
  lost-claim report. Record the abort and the evidence either way.

### Recording

Post on `#8583` and `#16874`: the window's start / sever / restore
times, the participating clients and builds, each client's
`replica_sync` JSON, and the step-6 accounting. A passing drill
checks the final acceptance box on both issues.

### Schedule registry

Before booking a deployed drill window, check active backup and maintenance
cadences (Surface 2 laptop timers, Surface 4 GitHub Actions workflows such as
`fleet-queue-backup-d1.yml`, and Surface 6 PM-stack intervals) in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
so the sever window does not collide with a scheduled snapshot.
