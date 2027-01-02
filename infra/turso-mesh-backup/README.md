# turso-mesh-backup — mesh class-A restic leg (#13455 slice 2, #14247)

The runner is
`pkgs/cold-store-reaper/scripts/turso-mesh-restic-runner.py`: per
active class-A database (`fleet-platform`, `atlas`) it runs
the export seam (the `export-turso.sh` proven path with its repair
filter), builds the slice-1 export manifest, streams the dump through
zstd, and takes one restic snapshot — compressed dump + manifest
together — tagged `class-a`, `mesh=turso-mesh`, `db=<name>` against
the dedicated repository `restic-turso-mesh` (active offsite target:
the private dedicated Drive Restic repo `rclone:backupdrive:`, whose
folder may retain the historic name `supabase-backups`; migrated off
legacy R2). Retention after each run: keep-daily 7 /
keep-weekly 8 / keep-monthly 12 with `--prune` (design §5).

`systemd/` holds the templated service `turso-mesh-restic@.service`
and one timer per database implementing the slice-1 stagger plan
(`turso-mesh-class-a.py plan`): atlas Saturday, fleet-platform
Sunday, both 05:10 + `RandomizedDelaySec=30m`. The former Turso
`fleet-queue` source was deleted on 2026-12-24. Its Monday timer is
retired, and Fleet queue snapshots now go to [Drive](../fleet-queue-backup/docs/DRIVE-SNAPSHOT.md).
Do not reinstall or enable `turso-mesh-restic@fleet-queue.timer`.
Preserve historical Restic snapshots; this retirement changes no retention
or restore tooling.

The class-B daily composition is
`systemd/turso-mesh-restic-class-b.service` plus
`turso-mesh-restic-class-b.timer` (shipped in-repo; see
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) for live activation status — class-A
backup timers were installed/enabled 2026-12-03 under #14247/#14250,
and `turso-mesh-restic-class-b.timer` was installed/enabled/active
2026-12-05). Its strict entrypoint is
`pkgs/cold-store-reaper/scripts/turso-mesh-restic-class-b-daily.sh`
(`(--date YYYY-MM-DD | --today) [--no-retention] [--drive-only]`):
the timer unit invokes it with `--today --no-retention --drive-only`
(deferring retention and requiring `TURSO_MESH_RESTIC_REPOSITORY` to
match `rclone:backupdrive:?*`); a supervised/manual replay may pass
`--date YYYY-MM-DD`. It captures the complete one-name-per-line output of
`turso db list`, then passes that inventory and date through the class-B
cohort planner, class-B `turso-mesh-export-one.sh` adapter, and Restic
runner. The runner validates the due plan before export. Its JSON run
record includes date, cohort, excluded class-A names, and per-database
outcomes. The daily wrapper atomically persists the latest record at
`~/backups/mesh/class-b-last-run.json` (override with
`TURSO_MESH_RESTIC_RUN_RECORD`) and still writes the same JSON to the
journal. The #1841 watchdog names a failed service or each database in a
failed/retrying cohort when `watchdog.meshClassBEnable` is enabled; this is
separate from the incomplete quarterly restore matrix (`meshEnable`). A failed or
empty Turso inventory stops before the runner can export or snapshot
anything. The daily wrapper also atomically maintains
`~/backups/mesh/class-b-last-success.json`, carrying each current class-B
database's last successful snapshot time across cohort runs. A failed or
retrying database preserves its previous success time; a newly discovered
database starts with a null success time, and databases removed from the
current inventory are removed from the ledger. The #1841 watchdog reports the oldest
snapshot age and fails with the database name when it is absent or older than
the configured 384-hour default. That 16-day bound allows the 14-day rotation,
one retry night, and timer jitter. The file path can be overridden with
`TURSO_MESH_RESTIC_LAST_SUCCESS_RECORD` for the daily runner and
`LAPTOP_BACKUPS_MESH_CLASS_B_LAST_SUCCESS_RECORD` for the watchdog.

The service's export seam is
`pkgs/cold-store-reaper/scripts/turso-mesh-export-one.sh [--class a|b]
--db NAME --dump PATH --sqlite PATH`. It defaults to class A (strictly
accepting one class-A database) and accepts `--class b` for class-B
cohort exports,
then invokes `export-turso.sh` with the named Turso platform token. The
existing repair, dedupe, vector-index and truncation checks run before
the repaired SQL dump and verified SQLite file are handed back to the
Restic runner; this mode does not call `cold-store put-backup`. The
runner locks and reuses one stable stage path per database so Restic
retention groups snapshots by the database's source path. It removes
the stage after each Restic run, including on failure, so later cycles
neither upload stale artifacts nor accumulate prior dump files.

The scheduled Drive-only launcher uses the same Platform API token and
organization (`TURSO_ORG`, default `dezren39`) for inventory as the exporter.
It requires a nonempty, valid database list and never falls back to an
interactive Turso CLI login on API failure.

The service EnvironmentFile is local-only and must be mode 0600.
The active offsite repository setting is `TURSO_MESH_RESTIC_REPOSITORY`
and must resolve to the existing private dedicated Drive Restic repo
(`rclone:backupdrive:`; a folder may retain the historic name
`supabase-backups`, which is not an S3 target). It also supplies
`TURSO_PLATFORM_API_TOKEN` and the variable named by
`TURSO_MESH_RESTIC_PASSWORD_ENV`. Never copy it into a checkout or Nix
store, and never print it. Do not initialize over migration history.

### Repairing a stale class-B launcher

From an authorized maintenance session, first choose an exact Fleet-tested
commit and run `infra/turso-mesh-backup/prepare-class-b-unit.sh CHECKOUT SHA`.
It stages tracked scripts and renders a candidate service in the private
XDG data directory. It does not edit systemd, credentials, or timers.
Validate the candidate with `systemd-analyze --user verify UNIT_PATH`.
Keep a copy of the current unit and make sure no class-B export is active.
Install the rendered unit as `~/.config/systemd/user/turso-mesh-restic-class-b.service`
and issue `systemctl --user daemon-reload`. Do not start the service or replace
the timer; let the already-enabled timer fire on schedule. Verify its
effective ExecStart resolves to the staged launcher and the environment
still identifies the existing dedicated Drive repository.

The staged unit defers retention. Confirm a fresh per-database receipt,
metadata coverage for the entire current inventory over the rotation,
and private Drive restore proof before changing retention or deleting any
legacy R2 history. Never use a disposable worktree as ExecStart.

Restic re-encrypts snapshot metadata when copying between repositories, so a
copied snapshot receives a new storage ID. Its `original` field retains the
source snapshot ID. Mesh verification compares these lineage IDs and rejects
missing, extra, or duplicate lineages without removing destination snapshots.

## Class-A restore verification (code#13463: R2, laptop, and Drive slices)

`pkgs/cold-store-reaper/scripts/turso-mesh-restore-verify.py run`
restores the newest tagged snapshot for each class-A database from one
selected store (`r2`, `laptop`, or `drive`) into temporary scratch,
rebuilds SQLite from the compressed dump, and compares the restored dump
SHA-256 plus every table's row count and content hash with the adjacent
export manifest. It writes the watchdog receipt
`<record-dir>/class-a.<store>.json` only after all three `CLASS_A_DATABASES`
entries in `turso-mesh-class-a.py` (`atlas`, `fleet-platform`, and preserved
historical `fleet-queue` snapshots) pass;
a failed restore or mismatch writes a failed receipt naming the database
and the mismatch.

Example, with the repository URL and password supplied by the existing
environment file:

```sh
python3 pkgs/cold-store-reaper/scripts/turso-mesh-restore-verify.py run \
  --store r2 \
  --repo "$TURSO_MESH_RESTIC_REPOSITORY" \
  --record-dir "$HOME/backups/mesh/restore-verification" \
  --password-env "$TURSO_MESH_RESTIC_PASSWORD_ENV"
```

The command reads the selected repository and writes only temporary
restore data plus the receipt.

The repo-shipped `systemd/turso-mesh-restore-verify-class-a-r2.service`
and `.timer` schedule this class-A/R2 verification for Tuesday at 08:10
with a 30-minute randomized delay, after the class-A snapshot stagger and
the daily class-B job. The service reads the R2 repository URL and the
Restic password-variable name from the local-only environment file. It
writes `class-a.r2.json` under `~/backups/mesh/restore-verification` and
uses the user's runtime directory for temporary restore data. The timer
is not installed or enabled yet, and the mesh watchdog stays disabled.

The repo-shipped `systemd/turso-mesh-restore-verify-class-a-laptop.service`
and `.timer` add the Wednesday 08:10 class-A/laptop slice, following the
Tuesday R2 slot one pair per week. The unit reads
`TURSO_MESH_LAPTOP_REPOSITORY` and the Restic password-variable name from
the same local-only environment file, and writes `class-a.laptop.json` to
the existing watchdog receipt directory. Its timer is not installed or
enabled yet, and the mesh watchdog stays disabled.

The repo-shipped `systemd/turso-mesh-restore-verify-class-a-drive.service`
and `.timer` add the Thursday 08:10 class-A/Drive slice, following the
laptop slot one pair per week. The unit reads `TURSO_MESH_DRIVE_REPOSITORY`
and the Restic password-variable name from the same local-only environment
file, and writes `class-a.drive.json` to the shared watchdog receipt
directory. Its timer is not installed or enabled; the remaining leg/store
pairs are unscheduled, and the mesh watchdog stays disabled.

## Systemd Timer Inventory

The repo-shipped user timers under `systemd/` are tracked in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 2b):

| Timer Unit                                                                                                         | Schedule                                                                     | Target Service                                     | Scope                                                       |
| :----------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- | :------------------------------------------------- | :---------------------------------------------------------- |
| [`systemd/turso-mesh-restic@atlas.timer`](systemd/turso-mesh-restic@atlas.timer)                                   | `OnCalendar=Sat *-*-* 05:10:00`, `Persistent=true`, `RandomizedDelaySec=30m` | `turso-mesh-restic@atlas.service`                  | Class-A weekly backup (`atlas`)                             |
| [`systemd/turso-mesh-restic@fleet-platform.timer`](systemd/turso-mesh-restic@fleet-platform.timer)                 | `OnCalendar=Sun *-*-* 05:10:00`, `Persistent=true`, `RandomizedDelaySec=30m` | `turso-mesh-restic@fleet-platform.service`         | Class-A weekly backup (`fleet-platform`)                    |
| [`systemd/turso-mesh-restic-class-b.timer`](systemd/turso-mesh-restic-class-b.timer)                               | `OnCalendar=*-*-* 06:10:00`, `Persistent=true`, `RandomizedDelaySec=30m`     | `turso-mesh-restic-class-b.service`                | Class-B daily cohort backup                                 |
| [`systemd/turso-mesh-restore-verify-class-a-r2.timer`](systemd/turso-mesh-restore-verify-class-a-r2.timer)         | `OnCalendar=Tue *-*-* 08:10:00`, `Persistent=true`, `RandomizedDelaySec=30m` | `turso-mesh-restore-verify-class-a-r2.service`     | Class-A weekly restore verify (`r2`, not yet installed)     |
| [`systemd/turso-mesh-restore-verify-class-a-laptop.timer`](systemd/turso-mesh-restore-verify-class-a-laptop.timer) | `OnCalendar=Wed *-*-* 08:10:00`, `Persistent=true`, `RandomizedDelaySec=30m` | `turso-mesh-restore-verify-class-a-laptop.service` | Class-A weekly restore verify (`laptop`, not yet installed) |
| [`systemd/turso-mesh-restore-verify-class-a-drive.timer`](systemd/turso-mesh-restore-verify-class-a-drive.timer)   | `OnCalendar=Thu *-*-* 08:10:00`, `Persistent=true`, `RandomizedDelaySec=30m` | `turso-mesh-restore-verify-class-a-drive.service`  | Class-A weekly restore verify (`drive`, not yet installed)  |
