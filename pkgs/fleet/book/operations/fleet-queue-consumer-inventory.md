# fleet-queue consumer inventory (2026-12-11)

Read-only audit for code#22556. This records the live route evidence observed on
2026-12-11 and the checked-in consumer wiring. The label `Turso` in the native
client names its libSQL/Hrana protocol; it does not identify the physical
database. The D1 gateway route below is backed by D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`).

| Consumer | Read/write path | Verified route and status |
| --- | --- | --- |
| Native `fleet queue` / `repo-queue` verbs, including `health`, `list`, and `lane-share` | CLI → local queue broker → Hrana/libSQL | The active `queue-broker.service` has `QUEUE_BROKER_TURSO_URL=https://d1-gateway.developing-today.workers.dev/db/fleet-queue` in its `d1.conf` drop-in. `fleet queue health` succeeded during this audit and printed `project: d1-gateway.developing-today.workers.dev (resolved via turso)`. Thus its configured physical store is the D1 gateway, despite the protocol label. |
| Hosted queue door | Worker → `QUEUE_D1` binding | `pkgs/fleet/hosted-worker/wrangler.toml` binds `QUEUE_D1` to D1 `fleet-queue`, ID `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`. The last successful authenticated live health evidence is recorded on [#22556](https://github.com/developing-today/code/issues/22556#issuecomment-7634498803): HTTP 200, `backend=d1`. A fresh probe during this audit returned 403, so the prior live response is retained as dated evidence rather than represented as a fresh result. |
| OpenCode claimant lane-ledger read | `pm-stack/opencode-claimant/poll.py` → `~/tools/turso-exec.py` → direct SQL read | **Still reaches the old Turso service.** The caller selects database `fleet-queue`; the current home helper mints a database token at `api.turso.tech`, then posts to `https://fleet-queue-dezren39.aws-us-east-1.turso.io/v2/pipeline`. The checked-in `pkgs/fleet/turso-exec.py` has the same direct-Turso route. No D1 gateway route is configured for this read. The claimant has no active user-systemd service or timer on the audited seat. This is a remaining consumer to migrate before the cutover can be called complete. |
| `fleet-fetch.py` repository snapshot event writer | Script → libSQL/Hrana pipeline | The checked-in URL is `https://d1-gateway.developing-today.workers.dev/db/fleet-queue`; it writes the `agent_repo_snapshots`/event path. Its legacy `TURSO` names and token name are protocol/credential labels, not evidence of a Turso destination. |
| Event-drain runner | Script → configurable libSQL/Hrana pipeline | `scripts/fleet/event-drain/drain_events.py` requires `--turso-url` or `TURSO_QUEUE_URL`; it has no compiled URL default. The repo does not establish the live invocation's configured URL, so this audit does not count it as D1-verified. Its invocation configuration must be inspected before its next live run. |
| Queue backup | Scheduled D1 export → D1 backup; separate weekly archive copy | The active export timer is `fleet-queue-backup-export-d1.timer`; it reads the live D1 source into D1 `fleet-queue-backup`. The separate weekly archive job copies that backup to Turso `d1-backup-fleet-queue-backup`; it is not a live queue reader or a route back to the former Turso `fleet-queue` database. |

## Disposition

Native queue CLI reads are on D1 through the configured D1 gateway and passed a
live health check. The hosted queue door is bound to the same D1 database, with
its last successful live health response linked above. The OpenCode claimant's
ledger helper is the confirmed stale direct-Turso reader. The event-drain
invocation route remains unverified. This audit does not change endpoints,
database contents, services, timers, or credentials. Follow-up work is to move
the claimant ledger read onto the D1 gateway and verify the event-drain
invocation's `TURSO_QUEUE_URL` before declaring the reader cutover complete.
