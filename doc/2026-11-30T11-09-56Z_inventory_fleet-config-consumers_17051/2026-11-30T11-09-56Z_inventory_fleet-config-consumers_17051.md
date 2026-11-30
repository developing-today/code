# Consumer and D1 inventory — fleet-config cutover slice 1 (#17051)

- **Kind:** inventory record (implementation slice 1 of the #5695 tiny-config D1 cutover)
- **Issue:** [#17051](https://github.com/developing-today/code/issues/17051) (follow-on 3 of #5695), slice 1 per the design record `doc/2026-11-24T05-52-04Z_design_tiny-config-d1-cutover/` §5
- **Taken:** 2026-11-30T11:09Z by Archer lane 0437-D (alpha DRIVE). All D1 reads executed firsthand this run via the `cf` CLI against the live database (account token fetched by name only from the fleet secrets broker; value never recorded). Code/deployment evidence from GitHub code search over the `developing-today` and `dezren39` orgs this run.
- **Premise (lane 2222-E, on #17051):** the Supabase source (`muse-dev2`) is deleted and the 54 rows are already in D1; the remaining work is the consumer cutover. This record is that cutover's slice 1: the consumer and D1 inventory. Slices 2–4 (parity adapter, per-consumer flips, retirement) are separate work.

## 1. The D1 target — exactly one database

| Fact | Value (verified live 2026-11-30T11:0xZ) |
| --- | --- |
| Name | `fleet-config` |
| UUID | `71995a94-7184-4d69-a730-ff7604df02f1` |
| Created | 2026-11-07T04:59:02Z |
| Size | 90,112 bytes (unchanged from the 2026-11-30 #17049 reconciliation) |
| Schema of record | `pkgs/fleet-config/migrations/0001_fleet_config_schema.sql` (PR #17068, captured verbatim from this database) — the live DDL read this run matches it table for table |

## 2. Table matrix — deployed names, DDL shape, row keys (live reads, this run)

| # | Deployed table | Postgres original | Rows | Key range / key set | DDL notes |
| --- | --- | --- | --- | --- | --- |
| 1 | `ainventory_sources` | `ainventory.sources` | 42 | ids 1–28, 31–44 (29, 30 absent; 41 present) | `id INTEGER PRIMARY KEY`; cols `name, kind, drive_file_id, drive_modified_at, import_batch, imported_at, note` (all TEXT) |
| 2 | `automation_sources` | `automation.sources` | 2 | ids 1–2 ("Automation Meta" + its 2026-10-15 snapshot copy, kind `drive-workbook`) | same 8 cols; `id INTEGER` (no PK constraint in DDL) |
| 3 | `engineering_sources` | `engineering.sources` | 2 | ids 1–2 ("Engineering Research Ledger" ×2, kind `drive-workbook`) | `id INTEGER PRIMARY KEY`; same 8 cols |
| 4 | `finance_sources` | `finance.sources` | 1 | id 1 ("Finance Operations", kind `drive-workbook`) | same 8 cols; no PK constraint in DDL |
| 5 | `home_sources` | `home.sources` | 1 | id 2 only ("Home maintenance records (Google Drive)", kind `drive-records`) | same 8 cols; no PK constraint in DDL |
| 6 | `research_sources` | `research.sources` | 1 | id 1 ("Research & Discovery Operations", kind `drive-workbook`) | same 8 cols; no PK constraint in DDL |
| 7 | `ideas_sources` | `ideas.sources` | 3 | ids 1, 3, 4 (markdown registers + one backfill; `path` NULL on id 4) | `id INTEGER PRIMARY KEY`; cols `name, kind, path, note, mirrored_at` |
| 8 | `public_muse_notes` | `public.muse_notes` | 2 | ids 1–2 (titles "Supabase muse-dev is live", cat. `setup`, 2026-10-20; "Idea: shared agent state on Supabase", cat. `idea`, 2026-10-20) | `id INTEGER PRIMARY KEY`; cols `title, body, category, created_at` |

Total: **54 rows**, identical to the #17049 reconciliation (2026-11-30T04:52Z) and the 2026-11-18 recovery record. Backup-only ids 47/51/52 remain absent from D1 (they live only in the recovery archive). No D1-side writes have landed since the pilot: counts, key sets, and size are unchanged across the 2026-11-18, 2026-11-30T04:52Z, and this run's reads.

## 3. Consumer matrix — readers, writers, editors

Evidence standard: a consumer is listed only with code/deployment evidence found this run; anything not evidenced is marked **unknown**, never absent (design record §5, slice 1 acceptance).

| Consumer | Access path | Evidence | State |
| --- | --- | --- | --- |
| Sheet-domain ingest pipelines (ainventory, automation, engineering, finance, home, research, ideas) — read their domain's registry at run start | Historically: Supabase `muse-dev2` Postgres read at run start | Design record §9.2 as quoted in `doc/2026-11-30T02-40-00Z_design_d1-config-tables_5695/`: "The `sources` rows are read by the ingest pipelines at run start"; follow-on 3 (#17051) scope text. No code for these pipelines exists in `developing-today/code`, `developing-today/code-mirror`, or `dezren39/hatch-personal` (code searches for the table names, `drive_file_id`, `import_batch`, and `muse-dev2` this run return only docs, recovery tooling, and the schema of record) | **UNKNOWN — the pipelines' current deployment, schedule, and read target are not evidenced in either org's code.** The Supabase project they read is deleted, so a still-scheduled pipeline is either already repointed by an unrecorded change or failing silently. Locating one running pipeline (or its schedule) is the first step of slice 3, per domain. |
| `public_muse_notes` reader/editor | Unknown | Code searches for `muse_notes` / `public_muse_notes` across both orgs return only design/audit docs, census supplements, and the schema of record — no code consumer. The two rows are October-2026 setup/idea notes. | **No evidenced code consumer.** Per the design record's default: retain both rows and the table; the flip for this table is a recorded note to the manual reader path (follow-on 3 text), not a code change. Manual/ad-hoc readership is **unconfirmed**, not disproven. |
| Recovery writer — `scripts/recovery/import_config_sources.py` (this repo) | Turso-side recovery import (targets `fleet-platform` / reconcile-stage), explicitly "D1 untouched" per its docstring | File read this run: creates four missing `*_sources` tables and inserts five recovered records on the Turso recovery target | Not a D1 consumer; recorded here so slice 2 does not mistake it for the registry read path. It is the writer of record for the recovery archive the backup-only ids live in. |
| Schema of record — `pkgs/fleet-config/` (this repo) | Repo files only | `migrations/0001_fleet_config_schema.sql` + README (PR #17068) | Landed; not a runtime consumer. |
| Worker bindings to `fleet-config` | Cloudflare Worker D1 binding | Code search for the database UUID across GitHub returns no binding in either org (hits are unrelated public repos); lane 2222-E's #17049 search concurred for this repo | **None known.** The design record's Worker-binding read path is specified for the first edge consumer if one appears; none has. |
| Editors of the registries (who changes rows) | Historically the ingest/import path itself (`import_batch`, `imported_at`, `drive_modified_at` columns) | Column shape + recovery records | **UNKNOWN** — same unknown as the ingest pipelines; no editor UI or job is evidenced in either org's code. |

## 4. What this discharges and what remains

- **Slice 1 acceptance** (design record §5): this matrix names every table and every known consumer with evidence, access path, and last-observed revision (D1 reads 2026-11-30T11:0xZ; searches this run). Unknown remote consumers are marked unknown. Target confirmed as exactly one `fleet-config` D1; no new database.
- **Slice 2 (parity/access adapter)** can proceed against §2's key sets: a fresh D1-vs-archive comparison by stable key is reproducible from the recovery archive + this matrix.
- **Slice 3's real first step is locating one live ingest pipeline** (or proving a domain's pipeline no longer runs): the dual-read the follow-on body prescribes needs a running reader, and none is evidenced in code. If a domain's pipeline is found running against D1 already, its flip is an evidence note; if it is found still targeting the deleted Supabase project, the flip is the D1 HTTP API run-start read specified in the 2026-11-30 design record §"Read path".
- **#17051 stays open**: slices 2–4 and the 7-day rollback-window retirement remain. This record closes only the inventory slice.

## 5. Method / reproducibility

- D1 reads: `cf d1 query 71995a94-7184-4d69-a730-ff7604df02f1 --sql …` (tables list, per-table `COUNT/MIN/MAX(id)`, DDL from `sqlite_master`, key sets, registry name/kind rows; `public_muse_notes` read at title/category level only — bodies not reproduced here).
- Searches (2026-11-30, this run): GitHub code search for `fleet-config`, `muse_notes`, `ainventory_sources`, `drive_file_id`, `import_batch`, `muse-dev2`, and the database UUID, scoped to `org:developing-today`, `org:dezren39`, and `repo:dezren39/hatch-personal` as noted in §3.
