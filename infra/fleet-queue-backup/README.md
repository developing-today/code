# fleet-queue-backup

The backup leg of the fleet-queue store, built for issue #8584
(slice 6 of the fleet unification design, #8575): a scheduled export
of the live fleet-queue D1 database into a separate Cloudflare D1
backup database — same SQLite family, restorable — with a drilled
restore path. The backup D1 copy also serves as the analytics copy.

**Name contract:** the live queue database is D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`), reached by native clients
through `https://d1-gateway.developing-today.workers.dev/db/fleet-queue`.
The separate backup D1 database is `fleet-queue-backup`; it is a copy,
not the live queue plane. The former live Turso `fleet-queue` database
was deleted on 2026-12-24 after writes were blocked and verified stopped.
It is not an available rollback source. The current recovery source is
the D1 backup copy.

Per #8575's wipe test, the queue database holds coordination only —
claims, leases, heartbeats — so this backup is a convenience and an
analytics copy, never a second durable truth: durable truth lives on
GitHub. Losing the queue store entirely costs in-flight leases, not
decisions.

## Pieces

- `bin/export_to_d1.py` / `bin/delta_to_d1.py` — historical migration
  and cutover delta tooling for the former Turso queue source. That
  production database was deleted; neither is an active export or
  rollback path.
- `bin/restore_drill.py` — the historical Turso-target restore drill.
  Current recovery uses the D1-to-D1 drill below, not the retired
  live Turso queue.
- `bin/fq_common.py` — the shared clients and the dump builder.
- `bin/export_d1_to_d1.py` — the active CF-3 leg (#14943): a full
  logical export of the live D1 `fleet-queue` plane into the backup
  D1 `fleet-queue-backup`, through `fq_common.D1SourceClient` (the D1
  query API presented in the dump builder's client shape), with the
  same read-back count verification. It refuses to run when source
  and target names coincide. This is the daily export; the former
  Turso -> D1 leg is retired and must not replace the backup with an
  older queue snapshot.
- `bin/verify_backup_d1.py` — read-only D1 backup freshness and
  row-count monitor run by `.github/workflows/fleet-queue-backup-d1.yml`.
- `bin/restore_drill_d1.py` — the CF-3 restore drill: rebuilds the
  backup D1 copy into a scratch D1 database and verifies its counts
  and table set against the export record in the backup's meta
  table; `--drop-scratch` deletes the scratch after a clean drill.
- `bin/export_to_turso.py` — the reverse leg (backup mesh class D,
  #13458): a weekly export of the `fleet-queue-backup` D1 database
  into its dedicated Turso home `d1-backup-fleet-queue-backup`,
  staged and wholesale-replacing, with the import record kept in
  the home's `_d1_backup_home_meta` table. A failed import leaves
  the previous import intact.
- `bin/restore_drill_d1_home.py` — the class-D acceptance drill:
  rebuilds the D1 database from its Turso home into a local SQLite
  file and verifies counts against the home's import record.
- `systemd/` — the active daily user timer
  (`fleet-queue-backup-export-d1.timer`, 02:15 + up to 30 min
  randomized delay) exports live D1 `fleet-queue` to D1
  `fleet-queue-backup`; the weekly
  (`fleet-queue-backup-d1-home.timer`, Sundays 03:40 + up to 30 min
  randomized delay) copies that backup to its Turso backup home. The
  former daily `fleet-queue-backup-export.timer` is retired and
  disabled. Wrappers fetch credentials from Bitwarden by name at
  runtime. All three export services (`fleet-queue-backup-export-d1.service`,
  `fleet-queue-backup-export.service`, and `fleet-queue-backup-d1-home.service`)
  first run `systemd/update-checkout.sh` as ExecStartPre, which brings
  the service-owned checkout they were installed from to origin/main
  (refusing a dirty tree; warning and continuing on a fetch failure), so
  the units follow main and never depend on a working directory. Install
  with [`systemd/install-units.sh`](systemd/install-units.sh) from a dedicated checkout on the
  laptop (note: `install-units.sh` currently still enables the retired
  `fleet-queue-backup-export.timer` rather than
  `fleet-queue-backup-export-d1.timer`, so verify timer enablement
  against [`docs/RUNBOOK.md`](docs/RUNBOOK.md) after running it).
- [`docs/RUNBOOK.md`](docs/RUNBOOK.md) — the restore path, the drill procedure, and the
  freshness target.
- `tests/` — hermetic tests; sqlite3 is the oracle. Run every
  `tests/test_*.py` with `python3 -I` (the CI workflow's glob), plus
  the systemd entry-point tests:
  `bash systemd/test-export-arguments.sh`,
  `bash systemd/test-export-run-record.sh`,
  `bash systemd/test-install-units-main-checkout.sh`,
  `bash systemd/test-install-units-worktree.sh`,
  `bash systemd/test-update-checkout.sh`.
  All of these run in the `fleet-queue-backup tests` workflow
  ([`.github/workflows/fleet-queue-backup-tests.yml`](../../.github/workflows/fleet-queue-backup-tests.yml), push to `main`
  filtered to `infra/fleet-queue-backup/**`).
- [`.github/workflows/fleet-queue-backup-d1.yml`](../../.github/workflows/fleet-queue-backup-d1.yml) — the scheduled CF-3
  GitHub Actions backup workflow (`15 2 * * *` daily logical export
  and `45 10,16,22 * * *` UTC read-only row-count verification, plus
  `workflow_dispatch` with optional `verify_only`; #14943), tracked
  in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4) so backups continue
  even when the laptop timer host is offline.

## Credentials

Environment only, fetched by name, never written down:
`cloudflare.api-token-account-wide` (active D1 export source and target).
The retired Turso migration tools do not provide a rollback to the
deleted live queue. The active D1 restore drill (`bin/restore_drill_d1.py`) uses
`CLOUDFLARE_API_TOKEN` (`cloudflare.api-token-account-wide`) and
`CLOUDFLARE_ACCOUNT_ID`. The historical Turso-target restore drill
(`bin/restore_drill.py`) takes a scratch-target token via
`TURSO_TARGET_TOKEN` — never the production queue token. The class-D leg takes the home's token via
`TURSO_HOME_TOKEN` (`turso.d1-backup-fleet-queue-backup-rw-token`,
minted when the home is provisioned; see the runbook).

## Status against #8584

This directory covers the live D1 -> D1 backup leg and the retired
Turso -> D1 rollback path. The repo legs live in `infra/github-backup`
(Drive bundles via `github-backup-drive.timer` replacing retired R2 bundles, plain org mirrors, and their schedules). The Cloudflare rehost leg (`infra/github-backup/rehost/`) and freshness
probe ([`infra/github-backup/systemd/github-backup-freshness.timer`](../github-backup/systemd/github-backup-freshness.timer)) are
now shipped in-repo; remaining live rollout and enablement work is
tracked on #8584 and in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).

## Status against #13458 (mesh class D)

The D1 -> Turso home leg's code, weekly units, and hermetic tests
are in this directory; the home database itself is provisioned in
that issue's live leg (create `d1-backup-fleet-queue-backup`, mint
its token into the vault, install the units, first verified import
+ drill), which is recorded on #13458.
