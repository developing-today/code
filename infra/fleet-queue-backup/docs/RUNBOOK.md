# fleet-queue-backup runbook

## Verify without writing

Run `gh workflow run fleet-queue-backup-d1.yml --ref main -f verify_only=true`.
Omitting the input starts a real export. The read-only checks run at 10:45,
16:45 and 22:45 UTC and after the 02:15 UTC Actions export. Check the run
history even if the backup is fresh. The laptop timer below also runs and
can mask a missed cloud schedule. Neither process owns a shared lock.

Treat a missing, future or older-than-24-hour manifest, missing core table,
changed generation or count mismatch as a failed backup. Check both the
Actions log and laptop journal. If an export overlaps the check, wait for
completion and repeat the read-only command. Preserve the last good copy
and time-travel bookmark before any repair. A logical export traverses
tables over time. Equal counts alone cannot prove transactional consistency.

For a D1 recovery use `python3 bin/restore_drill_d1.py --create-scratch
--scratch-name fleet-queue-restore-drill-YYYYMMDD-HHMM` from this package
with a unique name. Keep the result. Check source and restored manifests,
foreign keys, active leases and representative task histories before
considering a traffic change. Never use the live name as a drill target.
Do not select the older Turso copy as an automatic write fallback.

## What is backed up, and how fresh it must be

Keep the live queue and its backup copy distinct:

- **Live queue database:** D1 `fleet-queue`
  (`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`), the queue's current
  source of truth. The former live Turso `fleet-queue` database was
  deleted on 2026-12-24; it is not an available rollback source or
  backup input.
- **Backup D1 database:** D1 `fleet-queue-backup`, a separate copy,
  never the live queue plane.

The daily D1-to-D1 export from live D1 `fleet-queue` into D1
`fleet-queue-backup` is declared both in GitHub Actions
(`.github/workflows/fleet-queue-backup-d1.yml`, `15 2 * * *` and `45 10,16,22 * * *` UTC +
`workflow_dispatch`, 45-minute timeout, keeping backups running even
when `amd-6` is offline) and as the laptop user timer
`fleet-queue-backup-export-d1.timer` (daily at 02:15 plus up to 30
minutes randomized delay), tracked in `doc/fleet-schedule-registry.md`. The former Turso-to-D1 timer is
retired and must remain disabled now that the former live Turso
`fleet-queue` database has been deleted. On 2026-12-11 the D1 timer was enabled; its
service completed successfully with 40 tables / 883,923 rows and
read-back counts matching at 2026-12-11T08:17:13Z. The subsequent D1
scratch restore drill passed on 2026-12-11 (39 tables / 912,498 rows
from the prior export record). See the current export record and
service journal for later runs; do not treat the earlier record as
current forever.

Freshness target: the D1 copy's `_fleet_queue_backup_meta` row
(key `export`) should be no more than 24 hours old. The unified
five-copy freshness readout that files an issue automatically when
a copy misses its target is still outstanding on #8584; until it
lands, check the active export service and timer journal
(`systemctl --user status fleet-queue-backup-export-d1.service`) and
read the meta row:

```sql
SELECT value FROM _fleet_queue_backup_meta WHERE key = 'export';
```

## The export, by hand

From a checkout on the laptop (credentials are fetched by name at
runtime; nothing else to configure):

```bash
systemctl --user start fleet-queue-backup-export-d1.service
```

or, without systemd, `systemd/run-export-d1.sh`. This is the live
D1-to-D1 export; a successful run ends with `read-back counts match`.
Anything else is a failed export and the previous D1 backup copy is
left as it was (the import replaces table contents only as a whole
verified dump — see below for what a partial failure means).

Provisioning the backup D1 database the first time is an explicit act:
`bin/export_d1_to_d1.py --create` (with the Cloudflare credentials
exported — see the module header). The scheduled wrapper never passes
`--create`.

## Restore (historical Turso target): D1 copy back into a Turso store

This is the historical Turso-target restore procedure (`bin/restore_drill.py`);
for the active Cloudflare D1 `fleet-queue` disaster recovery path, use the CF-3
D1-to-D1 restore procedure (`bin/restore_drill_d1.py`) in the next section.
Per the #8575 wipe test, the restored store only needs to serve
coordination again — durable truth is on GitHub, and lanes re-claim
in-flight work — but the restore is still verified like it matters,
because a silently wrong coordination store double-claims work.

1. Create the target database in the existing Turso org (a fresh
   name for a disaster; `fleet-queue-restore-drill` for a drill):

   ```bash
   turso db create fleet-queue-restored --tursodb
   turso db show fleet-queue-restored   # note the URL
   turso db tokens create fleet-queue-restored  # a write token
   ```

2. Run the drill tool against it — despite the name it is the
   restore: it rebuilds every table from the D1 copy and verifies
   counts against the export's recorded counts.

   ```bash
   TURSO_TARGET_TOKEN=<target token> \
   CLOUDFLARE_API_TOKEN=<account token> \
   CLOUDFLARE_ACCOUNT_ID=<account id> \
     python3 bin/restore_drill.py \
       --target-url https://fleet-queue-restored-dezren39.aws-us-east-1.turso.io
   ```

   It must end with `target counts match the export`. If it does
   not, the restored store is not trustworthy: destroy it and
   investigate the D1 copy before retrying.

3. Prove the restored store serves the real code path — a live
   claim through a broker pointed at it (scratch port, scratch
   token file; never the production broker's):

   ```bash
   printf '%s' '<target token>' > ~/restore-drill/turso-token
   printf '%s' '<any drill token>' > ~/restore-drill/broker-token
   QUEUE_BROKER_BIND=127.0.0.1:4899 \
   QUEUE_BROKER_SOCKET=~/restore-drill/broker.sock \
   QUEUE_BROKER_TOKEN_FILE=~/restore-drill/broker-token \
   QUEUE_BROKER_TURSO_URL=https://fleet-queue-restored-dezren39.aws-us-east-1.turso.io \
   QUEUE_BROKER_TURSO_TOKEN_FILE=~/restore-drill/turso-token \
     ~/tools/fleet serve queue-broker &
   REPO_QUEUE_BROKER_URL=http://127.0.0.1:4899 \
   QUEUE_BROKER_TOKEN_FILE=~/restore-drill/broker-token \
     ~/tools/fleet queue claim --worker restore-drill
   REPO_QUEUE_BROKER_URL=http://127.0.0.1:4899 \
   QUEUE_BROKER_TOKEN_FILE=~/restore-drill/broker-token \
     ~/tools/fleet queue list --status claimed
   ```

   The claim must succeed and the claimed task must be visible in
   the listing. Then stop the scratch broker and release or leave
   the drill claim to expire — it exists only in the restored
   store.

4. Disaster only: repoint the production broker at the restored
   database (its `QUEUE_BROKER_TURSO_URL` configuration) and restart
   it. For a drill, destroy the scratch database instead:
   `turso db destroy fleet-queue-restore-drill`.

## CF-3: the D1 plane as the backup source (#14943)

The live queue plane is D1 `fleet-queue`; the daily export reads that
source and writes the separate D1 backup `fleet-queue-backup`. The
code is `bin/export_d1_to_d1.py`, wrapper
`systemd/run-export-d1.sh`, and units
`fleet-queue-backup-export-d1.service/.timer`. The former
Turso-to-D1 timer is retired. Do not export the stale Turso queue into
the backup: it would replace the current backup with an older task
snapshot and a divergent events stream.

The live source is D1 `fleet-queue`. The former live Turso `fleet-queue`
database was deleted on 2026-12-24. The 2026-12-11 scheduled export
completed with read-back counts matching (40 tables / 883,923 rows, exported at
2026-12-11T08:17:13Z). A scratch restore drill also passed on
2026-12-11 against the prior backup record (39 tables / 912,498 rows).
Check the latest wrapper record and meta row before relying on freshness;
these dated counts are evidence of those runs, not a promise about later
runs or current timer status.

The former live Turso store was deleted on 2026-12-24, so rollback to
that queue is no longer available. If the live D1 plane is lost, restore
from the D1 backup into a fresh D1 database, verify it, and then point
the hosted queue door at the restored database as described below. The
separate Turso backup home is a backup target, never the old live queue.
Record any timer change in `doc/fleet-schedule-registry.md` in the same
pass.

**Restore drill against the D1 plane** (the CF-3 acceptance drill;
also the disaster path if the live D1 plane is lost — restore into
a fresh D1, verify, then point the hosted door at it):

```bash
CLOUDFLARE_API_TOKEN=<account token> \
CLOUDFLARE_ACCOUNT_ID=<account id> \
  python3 bin/restore_drill_d1.py \
    --scratch-name fleet-queue-restore-drill --create-scratch --drop-scratch
```

It must end with `restored counts match the export record`. The
drill restores from the backup copy (`fleet-queue-backup`), never
from the live plane, and refuses to use the backup or live name as
its scratch target.

## The D1 backup home (mesh class D, #13458)

The D1 copy itself is backed up weekly (Sundays 03:40, plus up to
30 min randomized delay, `fleet-queue-backup-d1-home.timer`) into a
dedicated Turso database, `d1-backup-fleet-queue-backup` — its
backup home under the mesh design (#9093 §6), giving the D1 side
Turso PITR plus the home's own mesh coverage. The home is a backup
target, never a live read path: each import replaces the previous
one wholesale, staged so a failed import leaves the previous import
intact, and the home's `_d1_backup_home_meta` row (key `import`)
records the source database, the import time, and the per-table row
counts of the copy it holds.

Provisioning the home the first time is an explicit act (the live
leg of #13458):

```bash
turso db create d1-backup-fleet-queue-backup --tursodb
turso db tokens create d1-backup-fleet-queue-backup  # a write token
# store the token in Bitwarden as
#   turso.d1-backup-fleet-queue-backup-rw-token
systemd/install-units.sh   # installs + enables the weekly timer too (note: currently still enables retired fleet-queue-backup-export.timer; re-verify it stays disabled and fleet-queue-backup-export-d1.timer stays enabled per CF-3 activation above)
systemctl --user start fleet-queue-backup-d1-home.service
```

A successful run ends with `read-back counts match`. Post the run's
import record (the meta row above, or the service's summary line)
on #13458.

Restore verification for the home: rebuild the D1 database from the
home into a local SQLite file and check the counts against the
import record:

```bash
TURSO_HOME_TOKEN=<home token> \
  python3 bin/restore_drill_d1_home.py \
    --out ~/restore-drill/d1-home-rebuilt.db \
    --d1-name fleet-queue-backup
```

It must end with `counts match the import record`. The rebuilt file
is a faithful SQLite copy of the D1 database's content; loading it
into a scratch D1 (via the D1 import API) is the disaster path if
the D1 database itself is ever lost.

## Failure notes

- Export fails at the D1 import step: D1 imports are whole-file;
  a failed import leaves the previous copy in place. Fix the cause
  (usually credentials or a schema object D1 rejects) and rerun —
  the dump drops and recreates its objects, so reruns are safe.
- A table's row count differs between source and read-back: the
  export reports the mismatching tables by name and exits non-zero.
  Do not treat the copy as current until a run verifies clean.
- The queue schema changes (a fleet-queue migration): the export is
  schema-agnostic — it copies whatever `sqlite_master` holds — so
  no change is needed here; the first export after a migration
  carries the new schema.
- The D1 home export fails during the import: the new copy was only
  staged; the previous import in the home is intact and still the
  recorded one. The run names the failing table or the smear
  (source counts moved mid-run — rerun when the daily export is not
  running). Fix the cause and rerun.
- The D1 home export fails during the swap, or the home shows
  `_d1retire_`-prefixed tables: a swap was interrupted. Do not
  delete them by hand — the next export run reads the swap marker
  and the import record, rolls an uncommitted swap back to the
  retiring tables, or drops the retiring tables of a committed one,
  before importing. Run the export again and confirm it verifies.
- The home's wrapper reports missing credentials: the home token
  (`turso.d1-backup-fleet-queue-backup-rw-token`) is minted at
  provisioning time (see the class-D section above); until it
  exists in Bitwarden the weekly service fails with that message,
  which is the visible unprovisioned state, not a fault.
