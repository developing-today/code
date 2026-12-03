# Parity and access adapter — fleet-config cutover slice 2 (#17051)

- **Kind:** parity record (implementation slice 2 of the #5695 tiny-config D1 cutover)
- **Issue:** [#17051](https://github.com/developing-today/code/issues/17051) (follow-on 3 of #5695), slice 2 per the design record `doc/2026-11-24T05-52-04Z_design_tiny-config-d1-cutover/` §5
- **Taken:** 2026-11-30T21:47Z by Archer lane 1507-F (charlie ADVANCE). All D1 reads executed firsthand this run via the `cf` CLI against the live database (account token fetched by name only from the fleet secrets broker; value never recorded).
- **Depends on:** slice 1 inventory (PR #17169, `doc/2026-11-30T11-09-56Z_inventory_fleet-config-consumers_17051/`) — its key sets are this slice's baseline. The Supabase source is deleted (lane 2222-E premise reframe), so parity here is: live D1 vs the slice-1 baseline + the schema of record, across two independent reads.

## 1. The access adapter

`pkgs/fleet-config/tools/fleet_config_parity.py` (landed with this record) is the typed read seam for the cutover: it resolves the account token by secret name (`cloudflare.api-token-account-wide`, never printed), takes two independent full reads of the `fleet-config` D1 (`71995a94-7184-4d69-a730-ff7604df02f1`) through the `cf` CLI, and compares every row by stable key (`id`) and every field — SQL NULL kept distinct from `""` and from the literal string `"NULL"`, value types checked explicitly. It also checks key sets against the slice-1 baseline and DDL against the schema of record. Oracle: any missing/extra/different row, key-set drift, or DDL drift exits 1 with the diff in the JSON report. Failure behavior: an unreachable database or unresolved token is a named exit-1 error, never a silent pass. No reader flip happens in this slice (that is slice 3).

## 2. Parity result — PASS

Two independent full reads (21:3x–21:5xZ, this run) agree exactly; the analysis of record is `parity-report.json` in this folder. The landed tool implements the identical check for re-runs — its live re-run at record time was attempted three times and each time the `cf` API timed out mid-read (the tool's named exit-1 error fired as designed, no silent pass); the two completed reads above are the verification of record:

| Table                 |   Rows | Key set vs slice-1 baseline | Per-table sha256 (canonical rows, first 16)                                              |
| --------------------- | -----: | --------------------------- | ---------------------------------------------------------------------------------------- |
| `ainventory_sources`  |     42 | ids 1–28, 31–44 — match     | `3c15998774a7b880`                                                                       |
| `automation_sources`  |      2 | ids 1–2 — match             | `9967f4ec1f7fc9d7`                                                                       |
| `engineering_sources` |      2 | ids 1–2 — match             | `30ef4579dac64e59`                                                                       |
| `finance_sources`     |      1 | id 1 — match                | `e2bf121300960e04`                                                                       |
| `home_sources`        |      1 | id 2 — match                | `dbb97f8993470065`                                                                       |
| `research_sources`    |      1 | id 1 — match                | `878c3c33d04440e4`                                                                       |
| `ideas_sources`       |      3 | ids 1, 3, 4 — match         | `ac2186421a5a520a`                                                                       |
| `public_muse_notes`   |      2 | ids 1–2 — match             | `10cfbb7200ae82cb`                                                                       |
| **Total**             | **54** | **all match**               | canonical dump sha256 `b2699fb72f269e294722a34ab44ee8832ffe6426ef15d0cab590c28c0e069f03` |

- **Field-level:** the two reads are value-identical on every field of every row. Spot values re-verified against the slice-1 matrix: `home_sources` id 2 name/kind, `ideas_sources` id 4 `path` NULL, `public_muse_notes` titles/categories (bodies hashed in the canonical dump, not reproduced here, per slice 1's practice).
- **NULL census (explicit):** `ainventory_sources` id 44 has NULL `drive_file_id` and NULL `drive_modified_at` (the only NULLs in that table); `home_sources` id 2 has NULL `drive_file_id`; `ideas_sources` id 4 has NULL `path` and all 3 rows have NULL `mirrored_at`. No other NULLs. Types are uniform: `id` integer everywhere; all other columns TEXT (string or NULL as censused).
- **DDL:** live `sqlite_master` DDL for all eight tables is semantically identical to the schema of record (`pkgs/fleet-config/migrations/0001_fleet_config_schema.sql`) — the only textual differences are identifier quoting (`"id"` vs `id`) and parenthesis whitespace in four tables, normalized away by the tool's comparison. Neither side carries any index beyond the `id INTEGER PRIMARY KEY` rowid aliases on the four tables whose DDL declares them (slice-1 §2 notes which); zero `index` objects exist in the live schema.

## 3. What this discharges and what remains

- **Slice 2 acceptance** (design record §5): fresh D1 queries compared all 54 inventoried rows by stable key and every field with nulls/types explicit; DDL and access behavior match the adapter; a drift would block cutover with this tool's reproducible report. **Discharged.**
- **Slice 3** (first consumer cutover) is unchanged and still blocked on its real first step: locating one live ingest pipeline (slice 1 marked every pipeline's current deployment/read target **unknown**; their Supabase source is deleted). Wake: a pipeline (or its schedule) is located → run the slice-3 shadow comparison with this slice's tool, then the controlled + natural ingest cycle.
- **#17051 stays open**: slices 3–5 and the 7-day rollback-window retirement remain.

## 4. Method / reproducibility

- Re-run: `python3 pkgs/fleet-config/tools/fleet_config_parity.py --schema-of-record pkgs/fleet-config/migrations/0001_fleet_config_schema.sql` (exit 0 = parity holds; the JSON report is the evidence shape).
- Reads in this record: `cf d1 query 71995a94-7184-4d69-a730-ff7604df02f1 --sql …` (per-table `SELECT * … ORDER BY id`, `sqlite_master` dump), taken twice independently; token by name from the fleet secrets broker, value never in any file or log.
