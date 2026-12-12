# fleet-queue consumer inventory (2026-12-11)

Read-only audit for code#22556. This records the live route evidence observed on
2026-12-11 and the checked-in consumer wiring. The label `Turso` in the native
client names its libSQL/Hrana protocol; it does not identify the physical
database. The D1 gateway route below is backed by D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`).

| Consumer | Read/write path | Verified route and status |
| --- | --- | --- |
| Native `fleet queue` / `repo-queue` verbs, including `health`, `list`, and `lane-share` | CLI → local queue broker → Hrana/libSQL | The active `queue-broker.service` has `QUEUE_BROKER_TURSO_URL=https://d1-gateway.developing-today.workers.dev/db/fleet-queue` in its `d1.conf` drop-in. `fleet queue health` succeeded during this audit and printed `project: d1-gateway.developing-today.workers.dev (resolved via turso)`. Thus its configured physical store is the D1 gateway, despite the protocol label. |
| Hosted queue door | Worker → `QUEUE_D1` binding | `pkgs/fleet/hosted-worker/wrangler.toml` binds `QUEUE_D1` to D1 `fleet-queue`, ID `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`. The last successful authenticated live health evidence is recorded on [#22556](https://github.com/developing-today/code/issues/22556#issuecomment-7634905352): HTTP 200, `backend=d1`. A fresh probe during this audit returned 403, so the prior live response is retained as dated evidence rather than represented as a fresh result. |
| OpenCode claimant lane-ledger read | `pm-stack/opencode-claimant/poll.py` → D1 gateway Hrana `/v2/pipeline` (read-only SELECT) | The claimant now targets `https://d1-gateway.developing-today.workers.dev/db/fleet-queue` and resolves `turso.fleet-queue-rw-token` through `fleet secrets get`; `FLEET_QUEUE_D1_URL` permits only that gateway or a loopback test server. No call to `~/tools/turso-exec.py` remains in the claimant. The separate `pkgs/fleet/turso-exec.py` helper still targets Turso but is not used by this reader. A live read-only probe through the same function with sentinel task ID `0` returned `{}` (no rows); no task records or writes were involved. The claimant has no active user-systemd service or timer on the audited seat. |
| `fleet-fetch.py` repository snapshot event writer | Script → libSQL/Hrana pipeline | The checked-in URL is `https://d1-gateway.developing-today.workers.dev/db/fleet-queue`; it writes the `agent_repo_snapshots`/event path. Its legacy `TURSO` names and token name are protocol/credential labels, not evidence of a Turso destination. |
| Event-drain runner | Script → configurable libSQL/Hrana pipeline | `scripts/fleet/event-drain/drain_events.py` requires `--turso-url` or `TURSO_QUEUE_URL`; it has no compiled URL default. The repo does not establish the live invocation's configured URL, so this audit does not count it as D1-verified. Its invocation configuration must be inspected before its next live run. |
| Queue backup | Scheduled D1 export → D1 backup; separate weekly archive copy | The active export timer is `fleet-queue-backup-export-d1.timer`; it reads the live D1 source into D1 `fleet-queue-backup`. The separate weekly archive job copies that backup to Turso `d1-backup-fleet-queue-backup`; it is not a live queue reader or a route back to the former Turso `fleet-queue` database. |

## Disposition

Native queue CLI reads are on D1 through the configured D1 gateway and passed a
live health check. The hosted queue door is bound to the same D1 database, with
its last successful live health response linked above. The claimant's
lane-ledger helper now uses the D1 gateway and passed a live sentinel-ID read;
the full claimant timer was not run. The event-drain invocation route remains
unverified. The separate `turso-exec.py` helper still
uses Turso for any remaining direct callers. No database contents, services,
timers, or production endpoint were changed. Follow-up work is to verify the
event-drain invocation's `TURSO_QUEUE_URL` and check the first live claimant read
before declaring the reader cutover complete.
