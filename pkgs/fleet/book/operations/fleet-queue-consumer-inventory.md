# fleet-queue consumer inventory (2026-12-12)

Read-only audit for code#22556. This records live route evidence observed on
2026-12-11 and 2026-12-12 and the checked-in consumer wiring. The label `Turso` in the native
client names its libSQL/Hrana protocol; it does not identify the physical
database. The D1 gateway route below is backed by D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`).

| Consumer                                                                                | Read/write path                                                                           | Verified route and status                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Native `fleet queue` / `repo-queue` verbs, including `health`, `list`, and `lane-share` | CLI → local queue broker → Hrana/libSQL                                                   | The active `queue-broker.service` has `QUEUE_BROKER_TURSO_URL=https://d1-gateway.developing-today.workers.dev/db/fleet-queue` in its `d1.conf` drop-in. `fleet queue health` succeeded during this audit and printed `project: d1-gateway.developing-today.workers.dev (resolved via turso)`. Thus its configured physical store is the D1 gateway, despite the protocol label.                                                                                                                                                                                                                                                           |
| Hosted queue door                                                                       | Worker → `QUEUE_D1` binding                                                               | `pkgs/fleet/hosted-worker/wrangler.toml` binds `QUEUE_D1` to D1 `fleet-queue`, ID `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`. The last successful authenticated live health evidence is recorded on [#22556](https://github.com/developing-today/code/issues/22556#issuecomment-7634905352): HTTP 200, `backend=d1`. A fresh probe during this audit returned 403, so the prior live response is retained as dated evidence rather than represented as a fresh result.                                                                                                                                                                        |
| OpenCode claimant lane-ledger read                                                      | `pm-stack/opencode-claimant/poll.py` → D1 gateway Hrana `/v2/pipeline` (read-only SELECT) | The claimant now targets `https://d1-gateway.developing-today.workers.dev/db/fleet-queue` and resolves `turso.fleet-queue-rw-token` through `fleet secrets get`; `FLEET_QUEUE_D1_URL` permits only that gateway or a loopback test server. No call to `~/tools/turso-exec.py` remains in the claimant. The separate `pkgs/fleet/turso-exec.py` helper routes fleet-queue to D1 and is not used by this reader. A live read-only probe through the same function with sentinel task ID `0` returned `{}` (no rows); no task records or writes were involved. The claimant has no active user-systemd service or timer on the audited seat. |
| `fleet-fetch.py` repository snapshot event writer                                       | Script → libSQL/Hrana pipeline                                                            | The checked-in URL is `https://d1-gateway.developing-today.workers.dev/db/fleet-queue`; it writes the `agent_repo_snapshots`/event path. Its legacy `TURSO` names and token name are protocol/credential labels, not evidence of a Turso destination.                                                                                                                                                                                                                                                                                                                                                                                     |
| Event-drain runner                                                                      | Script → configurable libSQL/Hrana pipeline                                               | `scripts/fleet/event-drain/drain_events.py` requires `--turso-url` or `TURSO_QUEUE_URL`; it has no compiled URL default. Its report now exposes a safe configured endpoint identity (scheme/host and the known queue path; other paths are redacted), but the live hook invocation remains unverified until its next report is read back. That report does not establish the live invocation's configured URL. Do not change the route before that evidence.                                                                                                                                                                              |
| Queue backup                                                                            | Scheduled D1 export → D1 backup; separate weekly archive copy                             | The active export timer is `fleet-queue-backup-export-d1.timer` (`infra/fleet-queue-backup/systemd/fleet-queue-backup-export-d1.timer`, `OnCalendar=*-*-* 02:15:00`, `RandomizedDelaySec=30m`, `Persistent=true`; inventoried in `doc/fleet-schedule-registry.md`); it reads the live D1 source into D1 `fleet-queue-backup`. The separate weekly archive job copies that backup to Turso `d1-backup-fleet-queue-backup`; it is not a live queue reader or a route back to the former Turso `fleet-queue` database.                                                                                                                                                                                                                                                                                                                          |

## D1 lane-share live readback (2026-12-12)

Read-only commands from the native Fleet CLI:

```text
fleet queue health
project: d1-gateway.developing-today.workers.dev (resolved via turso)

fleet queue lane-share --from 2026-12-05 --through 2026-12-11
```

The lane-share JSON returned seven daily rows totaling **761 terminal tasks**:
**0 OpenCode, 0 direct, 761 excluded**. The exclusions reconcile to **673
unrecorded, 76 cancelled, and 12 failed**; every day's `executed_share` is
`null`. This confirms the native CLI read/output path reaches the D1 gateway,
and also shows that the current seven-day window has no attributed executions.
It does not establish a usable lane-share percentage or claim/lease atomicity.

The issue's `monitor-digest.py` reference does not name a current file in
`origin/main`: `rg --files | rg -i 'monitor.?digest'` returned no paths. No
consumer output is claimed for that reference; the live command verified here
is `fleet queue lane-share`.

## Disposition update (2026-12-12)

Native queue CLI reads are on D1 through the configured D1 gateway: the fresh
health read succeeded, and `lane-share` returned the seven-day report above.
The report has no attributable executions, so its share is `null`; treat that
as a ledger-coverage gap rather than a zero-percent result. The hosted queue
door is bound to the same D1 database, with its last successful live health
response linked above. The claimant's lane-ledger helper now uses the D1
gateway. The first live read-only sentinel-ID probe through that helper returned `{}` (no rows)
for sentinel task ID `0`, as recorded on
[#22556](https://github.com/developing-today/code/issues/22556#issuecomment-7649664765);
the full claimant timer has not been run. The event-drain invocation route
remains unverified. The helper changed in [#24301](https://github.com/developing-today/code/pull/24301). Only non-queue databases retain Turso routing. The referenced `monitor-digest.py` is absent from this
checkout. No database contents, services, timers, or production endpoint were
changed. Follow-up work is to verify the event-drain invocation's
`TURSO_QUEUE_URL` from its next natural report; do not infer the live route from
source configuration or trigger a run to produce evidence.

## Deployment audit, December 23, 2026 at 08:08 UTC

The live AMD broker process used the D1 gateway. Native health returned
20,370 rows for repo-health-code-pilot. Eight days of lane-share returned
465 terminal tasks, all excluded. This verifies reads, not the separate
fleet-hosted door migration or the two-client partition drill in #14987 and #22556.
The user expiry, sweeper and D1 export timers last succeeded. Coverage
reconciliation failed enumerating all four repositories via GitHub.

| Read-only observations       | D1 via gateway          | Legacy Turso            |
| ---------------------------- | ----------------------- | ----------------------- |
| Tasks and last update (UTC)  | 26,242, Dec 23 08:08:25 | 21,183, Nov 26 13:18:38 |
| Events                       | 687,412                 | 432,852                 |
| Last fetcher watermark (UTC) | Dec 17 23:53:00         | Dec 23 07:53:29         |

The subsequent 08:09 UTC read saw three webhook snapshots and one fetcher
snapshot on D1. All four Turso snapshots were from the fetcher. Webhook
activity does not demonstrate a healthy fetcher. These counts do not
prove row-level parity. Never import legacy tables over newer D1 state.

### Hatch deployment and recovery

[The first seat and remaining writer](https://github.com/developing-today/code/issues/22556#issuecomment-7741093704)
must be distinguished. The AMD clones are inactive. At this audit no
Hatch peer was online over the laptop tailnet. A repository update alone
does not establish installation on a seat.

1. On each authenticated seat inspect the system and user timers, the
   service ExecStart and the deployed file digest. The observed timer
   runs at minutes 03, 13, 23, 33, 43 and 53. Preserve existing files
   outside the scheduled path and record the last known good D1 revision.
2. Between runs install the reviewed versions of both fleet-fetch.py and
   turso-exec.py in the actual tools directory. Verify against pkgs/fleet
   allowing the deployed canonical-pointer header. Preserve permissions,
   use a same-directory atomic rename and leave the timer schedule intact.
3. Read the next three natural runs. Require db_write=ok, a D1 destination,
   advancing fetcher:last_run with all expected repos, snapshot_refresh
   events and a flat legacy write counter for at least 30 minutes. Check
   timestamps independently because usage counters lag. Investigate any
   stale seat before considering retirement.
4. On failure restore the known good D1 client, then repeat the checks.
   A rollback to a legacy store requires a separate coordinated writer
   pause, reconciled copy and recovery proof. Keep both databases and
   protections in place. A Worker versions rollback alone cannot rewind data.
