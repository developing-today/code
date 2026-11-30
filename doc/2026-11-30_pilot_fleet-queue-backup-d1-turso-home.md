# Pilot record — fleet-queue-backup D1 → Turso backup home (mesh class D, first database)

- Issue: #17628 (slice of #13458; programme #9093 scope item 3, leg D1 exports → Turso)
- Date: 2026-11-30
- Lane: xaltha 0900-FT
- Status of the pilot: **code complete and scheduled; live first run gated on one
  provisioning act** (see §6). This record is the runbook instantiation for the
  first database of the leg; the operator procedure itself also lives in
  `infra/fleet-queue-backup/docs/RUNBOOK.md` § "The D1 backup home".

## 0. What already exists (verified on main, 2026-11-30)

The leg's machinery landed in PR #13539 (merged 2026-11-23) and is not
re-implemented here:

- `infra/fleet-queue-backup/bin/export_to_turso.py` — the weekly export.
- `infra/fleet-queue-backup/bin/restore_drill_d1_home.py` — the restore drill.
- `infra/fleet-queue-backup/systemd/fleet-queue-backup-d1-home.timer` +
  `.service`, wrapper `systemd/run-d1-home-export.sh`, installed by
  `systemd/install-units.sh`; the units are installed on the laptop from the
  dedicated service-owned checkout and the timer is enabled (evidence on
  #13458, 2026-11-25: next fire Sun 2026-11-29 03:43 CST).
- Schedule registry row: `doc/fleet-schedule-registry.md` —
  `fleet-queue-backup-d1-home.timer`, `OnCalendar=Sun *-*-* 03:40:00` +
  `RandomizedDelaySec=30m`.

## 1. Export mechanics (item 1)

- Source: Cloudflare D1 database `fleet-queue-backup`, read through the D1
  query API using restore_drill's proven reader (keyset paging, `CAST AS TEXT`
  for integer columns). D1's own `_cf_KV` table is excluded — it is not part
  of the backup and the query API prohibits reading it.
- Command (scheduled form): `systemctl --user start
  fleet-queue-backup-d1-home.service`, whose wrapper
  `systemd/run-d1-home-export.sh` fetches credentials from Bitwarden by name
  at runtime and execs `python3 bin/export_to_turso.py`. By hand, from a
  checkout: `python3 bin/export_to_turso.py [--d1-name NAME] [--home-url URL]`.
- Artifact format: there is no intermediate SQL file. The export is a staged
  logical transfer — schema + rows are loaded into staging tables
  (`_d1stage_` prefix) in the home over the libsql HTTP API, verified, then
  swapped in (see §2). The durable artifact is the home database itself plus
  its import record (§2).
- Staging location: inside the Turso home, never on disk; a failed run leaves
  no partial artifact anywhere else.
- Credentials (by name only, never in the repo): `CLOUDFLARE_API_TOKEN`
  (Bitwarden `cloudflare.api-token-account-wide`), `CLOUDFLARE_ACCOUNT_ID`
  (discovered from the token's single visible account by the wrapper), and
  `TURSO_HOME_TOKEN` (Bitwarden `turso.d1-backup-fleet-queue-backup-rw-token`).

## 2. Turso backup-home target (item 2)

- Naming convention: one dedicated Turso database per D1 database, named
  `d1-backup-<d1-name>` — for this pilot, `d1-backup-fleet-queue-backup`
  (default home URL
  `https://d1-backup-fleet-queue-backup-dezren39.aws-us-east-1.turso.io`).
  The next D1 database applies the same rule mechanically.
- Import procedure: wholesale replace, staged. The new copy is loaded into
  staging tables and verified against the source before anything live moves;
  the swap writes a swap marker, renames live tables to the retiring prefix
  (`_d1retire_`), renames staging in, recreates indexes/views/triggers,
  verifies live counts, and only then writes the import record — record and
  marker agreeing by `import_id` is the commit point. Retiring tables are
  dropped only after the record lands; a later run that finds retiring
  tables reconciles an interrupted swap (roll back an uncommitted swap, drop
  a committed one's retiring set) before doing anything else.
- Integrity checks proving import matches export: the import record in the
  home's `_d1_backup_home_meta` table (key `import`) stores the source
  database name, import time, schema, and per-table row counts **of the rows
  actually loaded** — never a separate `COUNT(*)` pass (the #8584 smear
  lesson). A `COUNT(*)` cross-check that disagrees means the source moved
  mid-run and the run fails rather than recording a copy that never existed.
  A successful run ends with `read-back counts match`.

## 3. Restore verification (item 3)

- Tool: `python3 bin/restore_drill_d1_home.py --out <scratch.db>
  --d1-name fleet-queue-backup` (with `TURSO_HOME_TOKEN` in the
  environment).
- It reads the home's committed import record, loads every recorded table
  out of the home over the libsql HTTP API into a local SQLite file (the
  leg's "local SQLite equivalent" scratch target), and verifies the rebuilt
  per-table row counts against the record. It must end with `counts match
  the import record`; any difference exits non-zero. The drill never writes
  to the home or to any production store.
- The rebuilt SQLite file is a faithful copy of the D1 database's content;
  loading it into a scratch D1 via the D1 import API is the disaster path if
  the D1 database itself is ever lost.
- Pilot status: the drill cannot return a verdict until the home holds an
  import record — i.e. until §6's provisioning and first export happen. That
  first live export + drill pair is filed as a follow-on (see §6) rather
  than claimed here.

## 4. The appropriateness line for this DB class (item 4)

Why `fleet-queue-backup` belongs in a Turso home:

- It is SQL-shaped and small (a coordination store's copy: claims, leases,
  heartbeats and the backup meta), and D1's content is fully expressible as
  schema + rows, so a Turso (libsql/SQLite) home holds it losslessly.
- A Turso home gives the D1 side Turso point-in-time recovery plus the
  mesh's restic coverage — properties D1 alone does not give this copy.
- The home is a backup target, never a live read path, so the copy's
  consistency model (weekly wholesale replace) matches how it would
  actually be used: a restore source, not a replica.

Reason test for the next D1 database (apply in order):

1. Is it a pure replica of a Turso source? If yes, it is **out of scope** —
   its source's mesh coverage is its backup (record the exclusion by name
   on #13458). If no, continue.
2. Is its content fully schema + rows (no D1-only state beyond the excluded
   `_cf_KV`)? If no, stop and design the exception first. If yes, continue.
3. Would a weekly wholesale-replace copy satisfy its restore need? If yes,
   it is in scope: provision `d1-backup-<name>`, mint its rw token into
   Bitwarden as `turso.d1-backup-<name>-rw-token`, and schedule it on the
   same weekly slot pattern. If no (it needs finer-than-weekly recovery),
   it needs its own leg design, not this pilot's pattern.

## 5. Cadence, retention, and failure surfacing (item 5)

- Cadence: weekly — Sundays 03:40 local + up to 30 min randomized delay,
  `Persistent=true` (a missed fire runs at next boot).
- Retention: the mesh's 14-day rotation applies to the home through the
  mesh's own coverage of Turso homes; inside the home itself exactly one
  generation is live (the latest verified import), with the retiring set
  held only until the swap's commit point is recorded. Two weekly cycles
  therefore always leave at least one verified import in the home.
- Failure handling: a failed import leaves the previous import intact and
  still recorded — the home never holds an unverified copy as its record.
  The failure is visible in the service state
  (`systemctl --user status fleet-queue-backup-d1-home.service`) and, until
  provisioning completes, as the wrapper's explicit "credentials
  incomplete" message naming the missing Bitwarden entry — the visible
  unprovisioned state, not a silent skip. Freshness of the D1 side is
  watched under the backup-freshness watchdog (#1841, per #9093 scope
  item 5); a missed weekly cycle is a watchdog finding on that surface,
  and the import record's timestamp in `_d1_backup_home_meta` is the
  firsthand freshness evidence.

## 6. The one remaining live act (follow-on)

Provisioning, exactly as in the infra runbook:

```bash
turso db create d1-backup-fleet-queue-backup --tursodb
turso db tokens create d1-backup-fleet-queue-backup  # a write token
# store the token in Bitwarden as turso.d1-backup-fleet-queue-backup-rw-token
systemd/install-units.sh   # installs + enables the weekly timer too
systemctl --user start fleet-queue-backup-d1-home.service
```

Then post the run's import record on #13458 and run the §3 drill. As of the
2026-11-29 census on #13458 the home is not provisioned and the token entry
is absent from the vault — that provisioning act is the live first export's
only gate, and it is filed as a follow-on issue linked from #17628 so this
record does not claim a live run that has not happened.
