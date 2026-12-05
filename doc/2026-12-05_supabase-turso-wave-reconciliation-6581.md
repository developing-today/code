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

## Verification of this docs-only change

Oracle: the cited deletion/recovery/CI closeout records, the 19-table gate
contract, and current issue acceptance. Verify relative Markdown file links
exist, inspect the full diff, and run `git diff --check`. No application tests,
production parity measurements, deployment audits or retention runs are claimed.
