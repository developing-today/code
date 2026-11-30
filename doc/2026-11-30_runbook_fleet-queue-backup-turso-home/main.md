# Runbook — fleet-queue-backup D1 → Turso backup home (mesh class D pilot)

- Runbook / design record · Issue: developing-today/code#17628 (mesh
  slice of #13458, programme #9093 scope item 3) · Design:
  `doc/2026-11-23T16-34-18Z_design_backup_mesh/note.md` §2/§4/§6/§9 ·
  Code: `infra/fleet-queue-backup/` (`bin/export_to_turso.py`,
  `bin/restore_drill_d1_home.py`, `systemd/fleet-queue-backup-d1-home.*`)
- Status: the leg's code, weekly units, and hermetic tests are merged
  (PR #13539, per #13458). The Turso home itself is **not yet
  provisioned** — see §7 for the live first export, which is the
  follow-on this runbook hands off. Everything in §§1–6 describes the
  merged implementation, not a proposal.

This is the pilot instantiation of mesh class D (D1 databases →
Turso homes) for the first database, `fleet-queue-backup`. The next
D1 database follows this record section by section, substituting its
own names under the naming convention in §2.

## 0. Names, kept distinct

| Role | Name | Notes |
| --- | --- | --- |
| Live queue plane | `fleet-queue` | D1 after the CF-2 cutover (Turso before it). Never this leg's source or target. |
| Source of this leg | `fleet-queue-backup` (D1) | The backup D1 written daily by the #14943 D1→D1 export (`fleet-queue-backup-export-d1.timer`). A copy, not the live plane (`infra/fleet-queue-backup/README.md` name contract). |
| Backup home (target) | `d1-backup-fleet-queue-backup` (Turso) | Dedicated home under the §2 naming convention. A backup target, never a live read path. |

Confusing the first two rows is the standing hazard of this area:
the daily export writes `fleet-queue` → `fleet-queue-backup`; this
leg writes `fleet-queue-backup` → `d1-backup-fleet-queue-backup`.
`export_d1_to_d1.py` refuses to run when source and target names
coincide, and `export_to_turso.py` takes its source and home as
separate arguments for the same reason.

## 1. Export mechanics (item 1)

- **Tool:** `infra/fleet-queue-backup/bin/export_to_turso.py
  [--d1-name NAME] [--home-url URL]`. Defaults: `--d1-name
  fleet-queue-backup` (`fq_common.DEFAULT_D1_NAME`), `--home-url`
  the `d1-backup-fleet-queue-backup` libsql URL
  (`export_to_turso.DEFAULT_HOME_URL`).
- **Read path:** the source D1 is read through the D1 query API
  using `restore_drill`'s proven reader — keyset paging,
  `CAST AS TEXT` for integer columns, `_cf_KV` excluded — the same
  code that rebuilt a Turso store from this D1 copy in the #8584
  drill.
- **Artifact format:** there is no file artifact. The artifact is
  the imported copy inside the home database itself, plus its
  import record (§2). The staging location is inside the home:
  incoming tables are loaded under the `_d1stage_` prefix,
  verified, and swapped in (§2); nothing is staged on disk.
- **By hand** (from the service-owned checkout on the laptop;
  credentials are fetched by name at runtime, §3):

  ```bash
  systemctl --user start fleet-queue-backup-d1-home.service
  ```

  or, without systemd, `infra/fleet-queue-backup/systemd/run-d1-home-export.sh`,
  or the tool directly with the §3 variables exported. A successful
  run ends with `imported N tables / M rows … read-back counts
  match`.
- **Freshness target for this leg:** the home's import record
  (§2) is never more than 8 days old — the weekly cadence (§5)
  plus one day of slack. A record older than that is a missed
  cycle and is treated as a failure (§5), not as drift.

## 2. Turso backup home: naming, import, integrity (item 2)

- **Naming convention:** a D1 database `<name>` takes the dedicated
  Turso home `d1-backup-<name>` — here,
  `d1-backup-fleet-queue-backup`. One home per D1 database, never
  shared, and never the live database of the same or a similar
  name (the home for the queue backup is not `fleet-queue`).
- **Import procedure** (`export_to_turso.py`, wholesale replace,
  staged):
  1. Load every source table into its `_d1stage_` staging table.
  2. Verify the staging counts: the counts recorded are the rows
     actually loaded, never a separate `COUNT(*)` pass (the #8584
     smear lesson); a `COUNT(*)` cross-check that disagrees means
     the source moved mid-run and the run **fails** rather than
     recording a copy that never existed.
  3. Swap: write the incoming record as a swap marker, rename the
     old live tables to the `_d1retire_` prefix, rename the
     staging tables in, recreate indexes/views/triggers, verify
     the live counts, then write the import record and clear the
     marker. Record and marker agreeing (by `import_id`) is the
     commit point; retiring tables are dropped only after the
     record lands. A run that finds retiring tables at start
     reconciles first — roll back a never-committed swap, drop the
     retiring set of a committed one — before doing anything else.
  4. Any failure before the commit point leaves the previous
     import intact and live in the home.
- **Import record / integrity checks:** the home's
  `_d1_backup_home_meta` table holds the committed import record:
  source D1 name and UUID, `import_id`, import timestamp, the full
  source schema (every object's type/name/SQL, in creation
  order), and the per-table row counts actually loaded. Import
  matches export when (a) the staging counts equal the loaded
  counts, (b) the post-swap live counts equal the record, and
  (c) the schema objects named in the record are recreated in the
  home. There is no separate schema-hash field: the record carries
  the schema itself, and the restore drill (§3) rebuilds from
  exactly that recorded schema, so a schema divergence surfaces
  as a drill failure rather than passing silently.

## 3. Restore verification (item 3)

- **Tool:** `infra/fleet-queue-backup/bin/restore_drill_d1_home.py
  --out PATH [--home-url URL] [--d1-name NAME]`.
- **Procedure:** read the home's committed import record (the
  drill fails outright if there is none — nothing to verify);
  rebuild every recorded table from the home alone, over the
  libsql HTTP API, into a local SQLite file at `--out` (a scratch
  file, replaced if present), recreating indexes/views/triggers
  from the recorded schema after the rows land; verify the
  rebuilt per-table row counts against the record. A drill whose
  counts differ exits non-zero.
- **Discipline:** the drill never writes to the home or to any
  production store — it proves the home alone suffices to rebuild
  the D1 database's content, which is the property the mesh buys
  (design §9: backup-verified is not restore-verified). It is the
  class-D instantiation of the leg's restore-verification
  acceptance step.
- **When:** once at provisioning, as part of the first verified
  import (§7), and thereafter under the #13463
  restore-verification rotation (one leg × one store per week,
  every combination at least quarterly).
- **Credentials** (environment only, fetched by name, never
  written down): `CLOUDFLARE_API_TOKEN`
  (`cloudflare.api-token-account-wide`), `CLOUDFLARE_ACCOUNT_ID`,
  and `TURSO_HOME_TOKEN` (the home's vault entry,
  `turso.d1-backup-fleet-queue-backup-rw-token`). The export's
  systemd wrapper fetches them by name at runtime.

## 4. The appropriateness line, applied (item 4)

Design §6 gives a D1 database a Turso home **when all four hold**:
(1) the data is SQL-shaped and a SQL export is a faithful copy;
(2) the size is modest (order of hundreds of MB, not tens of GB);
(3) it has no other off-laptop/off-cloud copy; (4) wholesale-replace
semantics are acceptable — the home is a backup target, never a
live read path.

Applied to `fleet-queue-backup`:

1. **SQL-shaped, faithful export — yes.** The copy is SQLite-family
   on both sides; the export is a full logical export (schema +
   rows) through the same reader the #8584 restore drill proved.
2. **Modest size — yes.** The database holds queue coordination
   state and its analytics copy — claims, leases, heartbeats —
   orders of magnitude below the tens-of-GB exclusion scale.
3. **No other copy of the D1 side — yes.** The daily legs write
   *into* this D1; before this leg, the D1 database itself had no
   backup home (design §1). Its source being backed up is not a
   copy of it.
4. **Wholesale replace acceptable — yes.** Nothing reads the home
   live; the queue's durable truth is on GitHub (per the #8575
   wipe test the queue store holds coordination only), so a
   verified whole-copy replacement loses nothing a reader depends
   on.

**The replica exclusion, addressed head-on.** Design §6 excludes
"a D1 database that is a pure replica of a Turso source — the
source's mesh coverage is its backup". That exclusion does not
apply here: since the CF-2/CF-3 cutover (#14943), this D1's source
is the **live D1** `fleet-queue` plane, which has no Turso mesh
coverage of its own — `fleet-queue-backup` is the backup copy of
a D1-resident plane, and the D1 side is exactly what class D
exists to give a home.

**Reason test for the next D1 database** (the operator's form of
§6): name the database; answer the four questions above with
evidence, not adjectives; check the named exclusions (pure Turso
replica, already covered by an existing leg, OpenCode-scale size);
if all four hold and no exclusion names it, it takes a home named
`d1-backup-<name>`, a weekly slot staggered against this leg, and
a schedule-registry row in the PR that lands its leg.

## 5. Cadence, retention, failure surfacing (item 5)

- **Cadence:** weekly — `fleet-queue-backup-d1-home.timer`,
  `OnCalendar=Sun *-*-* 03:40:00` + `RandomizedDelaySec=30m`,
  `Persistent=true` (a missed Sunday fires at next boot), running
  `fleet-queue-backup-d1-home.service` on the laptop (user
  systemd). Registry row: `doc/fleet-schedule-registry.md`
  (`fleet-queue-backup-d1-home.timer`, landed with PR #13539).
  Both services first run `systemd/update-checkout.sh` as
  `ExecStartPre`, so the units follow origin/main and never depend
  on a working directory.
- **Retention inside the 14-day rotation:** the home holds exactly
  one current copy (wholesale replace — no in-home history). Its
  reach-back comes from the mesh around it: Turso PITR on the
  home reaches any point within 30 days, and the home is itself a
  class B mesh member (design §2), so it joins the 14-day restic
  rotation — at least two mesh snapshots inside every PITR
  window, per design §4's reasoning.
- **Failure handling:** a failed import leaves the previous import
  intact (§2) and fails the service — visible in
  `systemctl --user status fleet-queue-backup-d1-home.service`
  and in the home's import-record age (§1's 8-day target). The
  freshness watchdog (#1841, `laptop-backups-watchdog`) is the
  surfacing surface per #9093 scope item 5: a missed cycle is a
  watchdog finding, not a silent skip. Standing registry
  guidance: if a scheduled import cannot verify its counts,
  disable the timer, repair the cause (credentials, D1, Turso
  home), rerun by hand (§1), and only then re-enable — never
  re-enable onto an unverified home.

## 6. What this leg deliberately does not do

- It never touches the live queue plane: no read or write of D1
  `fleet-queue`, no change to the queue cutover (#14866 CF-2 /
  #14942 own it). The retired Turso→D1 direction's timer
  (`fleet-queue-backup-export.timer`) stays disabled; only the
  D1 successor (`fleet-queue-backup-export-d1.timer`, #14943)
  feeds this leg's source.
- It is not a second durable truth: the home is a backup and
  restore source for a coordination/analytics copy, and its
  recovery promise is exactly §3's drill, no wider (the caution
  of `doc/2026-11-25_design_backup-plane-hosted-recovery/main.md`).

## 7. Live first export — follow-on (acceptance handoff)

The code path above is merged and its units are declared in the
repo; the timer was installed and enabled on the laptop from the
service-owned checkout (evidence on #13458, 2026-11-25). What has
**not** happened, verified on #13458 (latest re-checks
2026-11-26/29): the Turso home `d1-backup-fleet-queue-backup` is
not provisioned and `turso.d1-backup-fleet-queue-backup-rw-token`
is absent from the fleet secrets list, so no scheduled import can
yet succeed. Provisioning is a credential-minting step owned by
#13458's live leg; this runbook therefore hands the live first
export off as a follow-on issue, filed with this record and
linked from #17628, #13458, and #9093. Its steps, in order:

1. Create the Turso database `d1-backup-fleet-queue-backup` in
   the existing Turso org; enable Delete Protection on it (the
   fleet-wide disposition, design §1).
2. Mint its write token into the vault by name:
   `turso.d1-backup-fleet-queue-backup-rw-token`.
3. Run the export by hand (§1); require the `read-back counts
   match` ending and a committed import record in
   `_d1_backup_home_meta`.
4. Run the restore drill (§3) against that import; require
   `counts match the import record`.
5. Record both results on the follow-on and on #13458; confirm
   the next Sunday timer fire imports without intervention.
