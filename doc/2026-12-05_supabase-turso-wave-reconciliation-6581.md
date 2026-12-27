# #6581 wave re-plan after muse-dev2 removal

Date: 2026-12-05. Lane: `oc-code-02`. Scope: reconcile the migration plan,
not execute a migration. No database access, production operation, schedule
change, reader flip, source drop, or secret change is performed or authorized.

## Decision and acceptance boundary

The November 6 plan's live-source assumptions are superseded: `muse-dev2`
has been deleted and is not to be recreated. Do not wait for a green PG
window, return readers to Supabase, or schedule drops against that project.
Removal of a source is **not** proof of a verified successor or its retention.

This record explicitly re-plans **every row** of #6581's wave table below,
using the first acceptance criterion's alternative, “or explicitly re-planned
on this issue.” Post this decision and its merged PR on #6581 before marking
that criterion satisfied. This is planning acceptance, not completed migration.
Keep #6581 open; the other two criteria are not established by this receipt:

- The expected shrink to a 60–80 MB Postgres core is no longer a possible
  end state. Replace that obsolete target with measured successor coverage,
  recorded non-replay of queue state, and a verified recovery path. The
  November 18 evidence is bounded, not proof that every current consumer works.
- Retention remains independent: mirror backup-of-record and CI hot/cold
  obligations require evidence of preservation, scheduled coverage and restore.
  Do not infer those from the source deletion or a design issue closing.

## Evidence of record (read 2026-12-05)

1. [November 18 cutover receipt](2026-11-18_supabase-turso-recovery.md),
   “Source and preservation” and “Activation and limits”: explicitly says the
   deleted project is not recreated; distinguishes archive preservation from
   application availability; remote producers and deployments remain outside
   its bounded verification.
2. [Final recovery receipt](2026-11-18_turso-recovery-final-receipt.md):
   130 tables / 623,584 records in the November 17 recovery archive, with
   source/archive SHA-256 and ordered COPY-value checks. It records 33,031
   operational inserts, **not** replacement of all live state. Eight
   queue/control destinations have 538 source keys absent from the current
   queue; these were deliberately archived, not replayed. Key coverage is
   not full source/current value parity.
3. [#13245](https://github.com/developing-today/code/issues/13245): Management
   API probe on November 23 returned 404 “Resource has been removed” and
   an empty project list. [#16822](https://github.com/developing-today/code/issues/16822)
   carries the dead-tool/pointer disposition, not a future project-delete task;
   it closed December 2 with inert pointers retained. These are recorded
   probes, not new production probes by this lane.
4. [CI closeout §9](2026-11-24T00-15-00Z_design_ci-events-turso-ledger/2026-11-24T00-15-00Z_design_ci-events-turso-ledger.md#9-closeout-addendum-2026-11-29-lane-1907-p)
   and [Worker closeout](../pkgs/github-ci/worker/README.md#cutover-closeout-2026-11-14-task-16806):
   all 11,203 PG dedupe keys covered after the four-row backfill; receiver
   and project deleted; Worker-only rollback. The 2027-02-04 PG archive-drop
   gate is expressly moot. The receiver-transition interval absent from both
   ledgers, recorded on [#5693](https://github.com/developing-today/code/issues/5693#issuecomment-6878835479),
   is not healed by that parity claim.
5. Live issue reads: [#5690](https://github.com/developing-today/code/issues/5690#issuecomment-7357672459)
   records design acceptance complete December 2, but is OPEN after a
   close-authority reopening; [#5692](https://github.com/developing-today/code/issues/5692#issuecomment-7437362090)
   is OPEN and parked on umbrella closure; #5691/#5693/#5695 are CLOSED.
   Design closure is not operational proof. No ownership/closure gate is
   required to do the next bounded evidence slice.

Atlas was searched first with `--context public-surface` (shareable ceiling),
query ID `01a24776-a069-734c-81e3-20c287a64bee`; no shareable results were
returned. Decisions here rely on the linked repository and live GitHub records,
not withheld search results.

## Replacement wave dispositions

| Original row                         | Re-plan / evidence                                                                                                                                                                                                                                                                                                                                                                          | Still required; no invented completion                                                                                                                                                                                                                                                                                          |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0 — pilot shadows (#5692/#5695)      | Supabase originals cannot still serve. Keep the pilot as historical copy evidence. D1 design #5695 closed; its [source-premise conflict](https://github.com/developing-today/code/issues/5695#issuecomment-7267394937) explicitly says follow-ons #17049–#17051 cannot copy from the removed project.                                                                                       | Reconcile actual configuration homes against the recovery receipt before any shadow retirement. D1 is outside these waves; neither design closure nor this record clears its implementation.                                                                                                                                    |
| 1a — sheet staging / curated (#5692) | Replace dual-ingest from live PG and PG rollback with a domain-by-domain successor/rebuild verification. Use the [19-table manifest](2026-11-24T00-50-11Z_design_sheet-staging-turso/inventory-19-tables.md) and [schema evidence gate](2026-11-24T00-50-11Z_design_sheet-staging-turso/live-schema-gate.md). Source backup/sheets are candidate recovery inputs, never a live PG fallback. | Current deployed DDL, real producer/reader deployments, identity/dedupe/batch semantics, parity and an ingest-cycle or documented frozen-capture oracle. Home remains unknown. Rebuildability must be demonstrated, not inferred from sheet-derived origins.                                                                    |
| 1b — mirror analytics (#5691)        | The [November 16 disposition](https://github.com/developing-today/code/issues/5691#issuecomment-6912158131) retired the exporter remainder and accepted a frozen November 6/7 snapshot. Replace dual-publish and archive-then-drop PG cleanup with preservation verification. Do not recreate/unpause a schedule from the old packet.                                                       | Identify the retained mirror/cold artifacts, checksum/coverage and restore evidence. The retirement disposition is dated evidence, not a fresh scheduler inventory. Later archive recovery does not prove a current periodic backup.                                                                                            |
| 2 — CI ledger (#5693)                | Accept the recorded receiver/reader cutover and dedupe-key proof, not a new dual-write operation. PG archive drop and PG rollback are moot; rollback is Worker redeploy.                                                                                                                                                                                                                    | 90-day hot policy is recorded; cold export beyond 90 days remains **unverified for #6581**. #5693's narrower design acceptance excludes cold export, but #6581 explicitly includes it. Record destination, retention, cadence and restore proof, or explicitly re-plan that obligation before claiming the retention criterion. |
| 3 — agent append streams (#5690)     | Consumer design/audit and sink builds are recorded in [agent-events-turso.md](fleet/agent-events-turso.md). Replace C4's green-PG export with verified backup/recovery coverage; PG cron disable/drop decisions have no remaining object. Never merge historical PG task IDs into the live event ID space.                                                                                  | Reconcile historical event/quota coverage by table/window and show current consumers, revalidation/prune behavior and backup coverage. A sink build, completed audit, and source removal do not prove all these operational gates. Preserve unknowns rather than claiming C1–C7 complete.                                       |
| 4 — RETIRE cleanup                   | Source-project drops are obsolete; do not run `finalize_pg.py` or wait for separate source-drop dates/decisions. Replace the 49-table drop operation with archive/disposition reconciliation against the recovery matrix.                                                                                                                                                                   | Map each original RETIRE table to a verified archive or explicit disposition. The 130-table archive totals are strong evidence, but do not themselves map the old 49-table classification or prove ongoing retention/restore.                                                                                                   |

## Next executable evidence slices (umbrella may remain open)

1. **#5692 successor evidence first, not `issue_closed:6581`.** Obtain an
   already-authorized SQLite target-schema artifact separately. Record its
   origin, acquisition time, deployed revision and SHA-256; run only the
   existing read-only inspector on the artifact:

   ```sh
   sha256sum /path/to/downloaded.sqlite
   python3 -I scripts/inspect_sheet_staging_schema.py --database /path/to/downloaded.sqlite
   ```

   Exit 1 and `live_gate_cleared=false` are expected for valid artifacts:
   catalogs cannot prove canonical writers, retry/uncertain-commit behavior,
   trigger semantics or live consumers. Store that output with the provenance;
   reconcile every gap against the manifest before choosing a real producer
   and isolated ingest/read-back oracle. Do not invent a refresh writer for
   frozen workbooks or choose home from its stale small row count. A schema
   artifact receipt is progress independently of umbrella closure, not a
   reader-flip authorization. No artifact was acquired/run in this slice.

2. **#5690 history and Wave 4 archive mapping.** Start from the existing
   [coverage matrix](2026-11-18_turso-recovery-coverage.json) and receipts;
   produce a table/window mapping with checksums, known conflicts and explicit
   no-replay entries. Read-only local inspection starts with:

   ```sh
   python3 -I -m json.tool doc/2026-11-18_turso-recovery-coverage.json
   ```

   Do not restore stale task/lease/lane/worker/control rows or invoke a
   deleted-project endpoint. Missing history is an evidence gap to resolve
   from verified backups, not a reason to wait for PG recovery.

3. **Retention closeout.** Inspect existing backup manifests/configuration and
   recorded run artifacts for mirror and CI; name exact table/window coverage,
   last successful export, checksum, retention and isolated restore result.
   Record “unknown” where absent. Historical recovery alone does not prove
   ongoing CI cold export or mirror backup cadence. Schedule changes and
   production pruning are outside this reconciliation.

The #5692-to-#6581 closure dependency must not be used to block these evidence
slices. Keep operational gaps on #6581 and its owning wave work; a design issue
can be reconciled against its own acceptance separately. This receipt neither
closes those children nor changes broker dependency state.

## Wave 3 historical windows and deliberate non-replay (code-h, task 27687)

Read 2026-12-05; docs-only. Live #6581 and #5690 have no `held`,
`user/owned` or `do-not-auto-edit` hold. Atlas public-surface query
`01a24849-653e-7890-947f-6db2ac04542b` returned no shareable hits; that is
not proof that history is absent. The parent lane owns queue state.
[PR #20231](https://github.com/developing-today/code/pull/20231) supplies
the re-plan above; [PR #20275](https://github.com/developing-today/code/pull/20275)
supplies the separate [49-table RETIRE crosswalk](2026-12-05_6581_wave4-retire-archive-crosswalk.md).
Neither is event/quota interval parity.

### Sources and window semantics

- **S1:** [#5690 body](https://github.com/developing-today/code/issues/5690)
  and [November 4 placement audit §9.2](2026-11-04T21-27-34Z_design_atlas_scaler_revision/2026-11-04T21-27-34Z_design_atlas_scaler_revision.md):
  158,802 events + 8,163 quotas = 166,965 rows. These are census counts,
  not the separate activity counters (159,546 inserts / 3 deletes since
  October 29). No row timestamp bounds or key manifests are supplied.
- **S2:** [November 6 provisional audit](https://github.com/developing-today/code/issues/5690#issuecomment-6691474011)
  reports roughly 9,300 quotas, but explicitly withholds gate acceptance.
  [Verified audit](https://github.com/developing-today/code/issues/5690#issuecomment-6692475121)
  records 213,066 events / 11,167 quotas. The [consumer record](fleet/agent-events-turso.md)
  also records the 30-day event prune; no full pre-prune history is promised.
  The [older queue checklist](fleet/queue-turso-cutover.md) says approximately
  196,000 events, without an exact capture time or watermark. Its source-return
  instructions are already superseded, not executable.
- **S3:** [Quota shadow receipt](https://github.com/developing-today/code/issues/5690#issuecomment-6692669396):
  `inserted_at <= 2026-11-06T18:24:59Z`, 11,222 distinct `(source,id,ts)`
  keys; `ts` range October 29 01:20:51Z–November 6 18:24:42.383Z;
  `sum(weekly_percent)=480818.77`, plus field samples. This is a bounded
  copy, not the verified audit's earlier 11,167-row census.
  [Writer cutover report](https://github.com/developing-today/code/issues/5690#issuecomment-6700437483)
  records 23 recorder additions (11,222 → 11,245) and a separate 17-row
  gatherer tick (2,425 → 2,442, opencode-quota scope), with deployment caveat.
  These are overlapping/scoped observations, not numbers to add together.
- **S4:** [November 7 F5 receipt](https://github.com/developing-today/code/issues/5690#issuecomment-6711337316):
  November 6 10:47:11Z backup, 203,004 corrected events, `pg_id` 1–206247,
  latest recorded event `2026-11-06T10:45:58.316938Z`. The staged export had
  a COPY NULL defect: 50,178 task IDs and 13,534 worker IDs were corrected
  before loading. Corrected JSONL SHA-256:
  `436c6a85e1cfb8d9fcbd67492c0e2dc5b0c47ef59c899134b11c8a876e780bab`.
  Insert assertions, zero-insert rerun and independent readback apply to
  `agent_events_pg_history`, **not** live `events`. The receipt leaves
  `pg_id > 206247` through the November 6 19:25Z outage unquantified.
- **S5:** [November 18 source receipt](2026-11-18_supabase-turso-recovery.md#source-and-preservation)
  dates the later pg_dump **November 17 23:00:48 UTC**. The
  [matrix](2026-11-18_turso-recovery-coverage.json) and
  [final receipt](2026-11-18_turso-recovery-final-receipt.md) record its
  November 18 reconciliation. Archive `fleet-supabase-recovery-20261117`
  contains all 130 tables / 623,584 records, with original decoded COPY
  values retained as TEXT/NULL. Compressed-source SHA-256:
  `e1ce4339a316f6402de27f8e0373558216afe52bbd570b81e52be155ebfd2634`;
  SQLite-archive SHA-256:
  `7473d9b37dc4361b720afdca19e792ce9ed04368a667ffad925ff279b5f1f632`.
  These are whole-artifact hashes, not new per-window hashes or fresh reads.
  Per-table hash artifacts and row-level manifests are not checked in.
- **S6:** [November 23 migration audit G1/G5](2026-11-23T23-15-07Z_design_turso-d1-migration-audit/2026-11-23T23-15-07Z_design_turso-d1-migration-audit.md)
  records 75,024 `fleet-platform.agent_quota_records` and 203,004
  `fleet-queue.agent_events_pg_history`. Its design proposals do not prove
  a D1 copy, ongoing retention or exact overlap with the November 17 archive.

### Window-to-matrix crosswalk

Every row below points to its source above and its matrix table, even when
only a **gap** can be recorded. Counts are deliberately plain integers for
read-only checking. `unknown` is not zero. Snapshot dates are not row-time
bounds unless explicitly stated. Approximate/provisional rows remain so.
The matrix has no per-day or per-watermark inventory: its larger totals do
not certify that any earlier window is a subset, nor measure loss or growth.

| Window               | Matrix table        | Historical count | Matrix archive count | Relationship / explicit gap                                                                                            |
| -------------------- | ------------------- | ---------------: | -------------------: | ---------------------------------------------------------------------------------------------------------------------- |
| E-audit-S1           | agent.events        |           158802 |               215529 | November 4 census; gap: no key/window overlap proof.                                                                   |
| E-checklist-S2       | agent.events        |          ~196000 |               215529 | Older approximate checklist; gap: capture bound and exact count unknown.                                               |
| E-verified-S2        | agent.events        |           213066 |               215529 | November 6 census; gap: no same-window key comparison.                                                                 |
| E-backup-S4          | agent.events        |           203004 |               215529 | Corrected history loaded separately; gap: cross-archive key/value comparison absent.                                   |
| E-tail-S4            | agent.events        |          unknown |               215529 | IDs >206247 through 19:25Z outage; gap: count and later archive membership unproven.                                   |
| E-archive-S5         | agent.events        |           215529 |               215529 | Exact archive; live queue key comparison only, no history-table parity or replay.                                      |
| E-history-S6         | agent.events        |           203004 |               215529 | November 23 separate history count repeats S4; gap: not proof of tail backfill.                                        |
| Q-audit-S1           | agent.quota_records |             8163 |                11418 | November 4 census; gap: exact earlier-window membership unproven.                                                      |
| Q-provisional-S2     | agent.quota_records |            ~9300 |                11418 | Provisional November 6 report; gap: approximate, not accepted parity evidence.                                         |
| Q-verified-S2        | agent.quota_records |            11167 |                11418 | Verified census before copy; gap: no earlier-window key manifest.                                                      |
| Q-shadow-S3          | agent.quota_records |            11222 |                11418 | Bounded November 6 copy; same count as later present keys, but gap: count equality does not identify the same key set. |
| Q-recorder-S3        | agent.quota_records |            11245 |                11418 | 23 additions reported at writer flip; gap: no cross-window overlap/deployment proof.                                   |
| Q-gatherer-before-S3 | agent.quota_records |             2425 |                11418 | Scoped opencode-quota counter; gap: not a whole-table census.                                                          |
| Q-gatherer-after-S3  | agent.quota_records |             2442 |                11418 | Same scoped counter after 17 additions; gap: no cross-archive membership proof.                                        |
| Q-archive-S5         | agent.quota_records |            11418 |                11418 | Exact archive; 11222 keys present +196 missing inserted, zero remaining missing; value conflicts retained.             |
| Q-platform-S6        | agent.quota_records |            75024 |                11418 | Later platform total; gap: no historical interval/value parity proof.                                                  |

The quota matrix targets `agent_quota_records` (fleet-platform in the final
receipt), composite key `(source,id,ts)`. It records **8,907 same-key differing
values** retained under missing-only insertion; temporal resolution remains a
gap. The 196 inserted quota rows are part of the 6,886-row historical import,
not an extra addition to the 33,031 operational total. Three new quota REAL
cells differed by at most one ULP from reviewed typed candidates; original
precision remains in the archive. This is neither bit-exact runtime parity
nor a check of all preexisting values.

For events, the matrix's `target=events` means key comparison against live
`fleet-queue`, not loading the PG history into that stream. PG and Turso IDs
are separate namespaces: **215,440 numerically present keys do not establish
matching historical event identities or values**. The 89 absent source keys
are preserved in the exact archive, not proof of lost history. Neither the
12,525 arithmetic difference between 215,529 and 203,004 nor the 2,463
between 215,529 and 213,066 is a verified backfill size. Resolving E-tail
requires archived key/time/value evidence; never replay PG IDs into live
`events` or reactivate stale `event_seen` controls to make totals agree.

### All eight intentional no-replay rows (S5)

Oracle: matrix status `alternate-queue-key-reconciled-no-stale-replay` and
final receipt “Coverage and deliberate non-replay.” All rows are from the
November 17 backup, compared November 18 against `fleet-queue`. Each has
`archive_exact=true`; `source_rows=archive_rows`. Destination counts below
are **dated comparison totals**, not today's state. Present/missing counts
are key-only, not value or namespace equivalence. Missing keys stay archived:
stale tasks, enabled lanes, worker states and control records must not be
silently reactivated. This policy also covers the event row, not just tasks.

| No-replay source            | Archive/source | Destination rows | Present keys | Missing keys |
| --------------------------- | -------------: | ---------------: | -----------: | -----------: |
| agent.checkpoints           |              2 |             9271 |            2 |            0 |
| agent.events                |         215529 |           307555 |       215440 |           89 |
| agent.lanes                 |             45 |              174 |           30 |           15 |
| agent.repo_snapshots        |              7 |                4 |            4 |            3 |
| agent.repo_task_lane_ledger |           3702 |             9669 |         3313 |          389 |
| agent.tasks                 |           9028 |            17792 |         9023 |            5 |
| agent.watermarks            |              5 |                6 |            2 |            3 |
| agent.workers               |             34 |               65 |            0 |           34 |
| **Total**                   |     **228352** |       **344536** |   **227814** |      **538** |

`agent.leases` is separately archive-only-empty (0 rows), not a ninth
key-reconciled row. Summed destination counts are bookkeeping across eight
tables, not unique global identities. The missing-key total is 538, including
89 events; do not add the 89 a second time or treat 538 as restored rows.

### Reproducible read-only evidence check

Oracle: S1–S6's enumerated windows, the dated matrix fields and final receipt's
538-key deliberate non-replay total. Run from the repository root; no imports
of project code, database/network calls, writes or queue operations occur.
It checks every crosswalk row's historical count and matrix association, all
eight no-replay row values/membership/totals, quota conflicts/recovery and
archive totals. It verifies transcription and accounting, **not** the missing
row-level/window parity. New source windows require updating this inventory;
this is not an automatic discovery of all future evidence.

```sh
python3 -I - <<'PY'
import json
from pathlib import Path
p = Path('doc/2026-12-05_supabase-turso-wave-reconciliation-6581.md')
s = p.read_text()
m = json.loads(Path('doc/2026-11-18_turso-recovery-coverage.json').read_text())
t = m['tables']
expected = {
    'E-audit-S1': '158802', 'E-checklist-S2': '~196000',
    'E-verified-S2': '213066', 'E-backup-S4': '203004',
    'E-tail-S4': 'unknown', 'E-archive-S5': '215529',
    'E-history-S6': '203004', 'Q-audit-S1': '8163',
    'Q-provisional-S2': '~9300', 'Q-verified-S2': '11167',
    'Q-shadow-S3': '11222', 'Q-recorder-S3': '11245',
    'Q-gatherer-before-S3': '2425', 'Q-gatherer-after-S3': '2442',
    'Q-archive-S5': '11418', 'Q-platform-S6': '75024',
}
rows = [list(map(str.strip, line.strip('|').split('|')))
        for line in s.splitlines() if line.startswith('| ')]
w = [r for r in rows if r[0].startswith(('E-', 'Q-'))]
assert len(w) == len(expected) and {r[0] for r in w} == set(expected), 'windows'
for ident, table, count, archived, disposition in w:
    assert table == ('agent.events' if ident.startswith('E-') else 'agent.quota_records')
    assert count == expected[ident] and int(archived) == t[table]['archive_rows']
    assert t[table]['archive_exact'] and disposition
nr = {k: v for k, v in t.items()
      if v['status'] == 'alternate-queue-key-reconciled-no-stale-replay'}
n = [r for r in rows if r[0] in nr]
assert len(n) == len(nr) == 8 and {r[0] for r in n} == set(nr), 'no-replay membership'
fields = ('archive_rows', 'destination_rows', 'present_keys', 'missing_keys')
for table, *values in n:
    v = nr[table]
    assert list(map(int, values)) == [v[f] for f in fields], table
    assert v['source_rows'] == v['archive_rows'] == v['present_keys'] + v['missing_keys']
    assert v['archive_exact'] and v['destination'] == 'fleet-queue' and v['reason']
totals = [sum(v[f] for v in nr.values()) for f in fields]
assert totals == [228352, 344536, 227814, 538]
total_row = next(r for r in rows if r[0] == '**Total**')
assert [int(x.strip('*')) for x in total_row[1:]] == totals
q = t['agent.quota_records']
c = q['pre_recovery_comparison']
assert [c[f] for f in ('source_rows', 'present_keys', 'missing_keys',
                       'same_key_different_values')] == [11418, 11222, 196, 8907]
assert c['keys'] == ['source', 'id', 'ts'] and q['recovered_rows'] == 196
assert q['remaining_missing_keys'] == 0 and m['operational_inserted_rows'] == 33031
assert t['agent.leases']['archive_rows'] == 0 and 'agent.leases' not in nr
assert len(t) == 130 and sum(v['archive_rows'] for v in t.values()) == 623584
print('PASS: 16 historical rows; 8 no-replay rows; 538 missing keys archived; quota/accounting exact')
print('GAPS remain: window/key/value overlap, quota conflicts, consumer and retention proof')
PY
```

Before this slice, the check fails `AssertionError: windows`: the re-plan
names the next slice but has no window/no-replay crosswalk. After this slice,
the check passes all 16 window rows and eight no-replay rows. Gap conclusions
remain unchanged by that success. No production archive was downloaded or
queried, no sink/writer/revalidator/pruner was exercised, and no retention or
isolated restore run was performed. Those operational and temporal evidence
gaps remain on #6581 / #5690; this slice does not close either issue.

## Verification of this docs-only change

Oracle: the cited deletion/recovery/CI closeout records, the 19-table gate
contract, and current issue acceptance. Verify relative Markdown file links
exist, inspect the full diff, and run `git diff --check`. No application tests,
production parity measurements, deployment audits or retention runs are claimed.
