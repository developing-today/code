# fleet-queue-backup

The backup leg of the fleet-queue store, built for issue #8584
(slice 6 of the fleet unification design, #8575): a scheduled export
of the fleet-queue Turso database into a Cloudflare D1 database —
same SQLite family, restorable — with a drilled restore path back
into Turso. The D1 copy also serves as the analytics copy.

**Name contract:** the live queue database is `fleet-queue` (Turso
today; D1 after CF-2's verified cutover). The separate backup D1
database is `fleet-queue-backup`; it remains the backup copy after
that cutover.

Per #8575's wipe test, the queue database holds coordination only —
claims, leases, heartbeats — so this backup is a convenience and an
analytics copy, never a second durable truth: durable truth lives on
GitHub. Losing the queue store entirely costs in-flight leases, not
decisions.

## Pieces

- `bin/export_to_d1.py` — full logical export (schema + rows) from
  Turso over the libsql HTTP API into D1 via the D1 import API, then
  a read-back verification of per-table row counts. Literals in the
  generated SQL are rendered by SQLite's `quote()` at the source.
- `bin/restore_drill.py` — the acceptance drill: reads the D1 copy
  back out through the D1 query API, loads it into a scratch Turso
  store with parameterized statements, and verifies the restored
  counts against the counts the export recorded in the copy's
  `_fleet_queue_backup_meta` table.
- `bin/fq_common.py` — the shared clients and the dump builder.
- `bin/export_d1_to_d1.py` — the CF-3 leg (#14943): a full logical
  export of the live D1 `fleet-queue` plane into the backup D1
  `fleet-queue-backup`, through `fq_common.D1SourceClient` (the D1
  query API presented in the dump builder's client shape), with the
  same read-back count verification. It refuses to run when source
  and target names coincide. This leg succeeds the Turso -> D1 leg
  as the daily export once CF-2's cutover is verified (activation in
  `docs/RUNBOOK.md`).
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
- `systemd/` — a daily user timer (`fleet-queue-backup-export.timer`,
  02:15 + up to 30 min randomized delay) and a weekly one
  (`fleet-queue-backup-d1-home.timer`, Sundays 03:40) whose wrappers
  fetch the credentials from Bitwarden by name at runtime. The CF-3
  successor pair (`fleet-queue-backup-export-d1.service/.timer`,
  wrapper `run-export-d1.sh`, same 02:15 slot) is installed by
  `install-units.sh`; the installer does not enable it. Check the live
  laptop unit state against CF-2 before treating the CF-3 source as the
  authoritative queue: on 2026-12-11 the D1 timer was enabled while
  the Turso timer was disabled, but CF-2 #14942 remained open. Both
  services first run `systemd/update-checkout.sh` as ExecStartPre,
  which brings the service-owned checkout they were installed from
  to origin/main (refusing a dirty tree; warning and continuing on a
  fetch failure), so the units follow main and never depend on a
  working directory. Install with `systemd/install-units.sh` from a
  dedicated checkout on the laptop.
- `docs/RUNBOOK.md` — the restore path, the drill procedure, and the
  freshness target.
- `tests/` — hermetic tests; sqlite3 is the oracle. Run every
  `tests/test_*.py` with `python3 -I` (the CI workflow's glob), plus
  the systemd entry-point tests:
  `bash systemd/test-export-arguments.sh`,
  `bash systemd/test-export-run-record.sh`,
  `bash systemd/test-install-units-main-checkout.sh`,
  `bash systemd/test-install-units-worktree.sh`,
  `bash systemd/test-update-checkout.sh`.
  All of these run in the `fleet-queue-backup tests` workflow.

## Credentials

Environment only, fetched by name, never written down:
`turso.fleet-queue-rw-token` (export source) and
`cloudflare.api-token-account-wide` (D1). The restore drill takes a
token for its scratch target via `TURSO_TARGET_TOKEN` — never the
production queue token. The class-D leg takes the home's token via
`TURSO_HOME_TOKEN` (`turso.d1-backup-fleet-queue-backup-rw-token`,
minted when the home is provisioned; see the runbook).

## Status against #8584

This directory covers the Turso -> D1 leg. The repo legs live in
`infra/github-backup` (R2 bundles, plain org mirrors and their
schedules). Still outstanding for #8584: the Cloudflare rehost leg
and the unified five-copy freshness/lag readout with automatic issue
filing; both are recorded on the issue.

## Status against #13458 (mesh class D)

The D1 -> Turso home leg's code, weekly units, and hermetic tests
are in this directory; the home database itself is provisioned in
that issue's live leg (create `d1-backup-fleet-queue-backup`, mint
its token into the vault, install the units, first verified import

- drill), which is recorded on #13458.
