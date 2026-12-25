# Research Supplement: Prometheus TSDB -- WAL, Compaction Spikes, Retention Sizing & Out-of-Order Ingestion

- **Batch**: `21513-b98` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G127`-`G129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Prometheus TSDB on-disk architecture, compaction headroom, retention mechanics, and out-of-order ingestion from [Prometheus Storage Documentation](https://prometheus.io/docs/prometheus/latest/storage/), [Prometheus Configuration](https://prometheus.io/docs/prometheus/latest/configuration/configuration/), and [Prometheus Command-Line Flags](https://prometheus.io/docs/prometheus/latest/command-line/prometheus/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 On-Disk Layout & WAL Compression

- **Active Head Directories**: Inside `storage.tsdb.path` (default `data/`), active uncompacted state lives in `wal/` (Write-Ahead Log and checkpoints), `chunks_head/` (memory-mapped Head chunks), and `wbl/` (Write-Behind Log for out-of-order samples). Excluding these directories during filesystem backup yields a coherent backup at the cost of losing the active WAL time range.
- **WAL Compression**: `storage.tsdb.wal-compression` (enabled by default since Prometheus v2.20.0) roughly halves WAL disk usage with minimal CPU overhead.

### 2.2 Retention Policies (`time` vs `size`) & Compaction Headroom

- **Whichever Triggers First**: If neither `storage.tsdb.retention.time` nor `storage.tsdb.retention.size` is set, retention defaults to **`15d`**. When both are configured, whichever limit is reached first triggers deletion.
- **Block-Granularity Deletion & Peak Floor**: Only persistent blocks are deleted for size retention, even though `wal/` and `chunks_head/` count toward total size. Consequently, the minimum viable disk floor is the 2-hour peak of `wal/` + `chunks_head/`. Expired block cleanup runs in the background and may take up to **2 hours**; blocks must be **fully expired** before removal.
- **Transient Compaction Overshoot**: Compaction merges smaller blocks into larger blocks spanning up to **10% of retention time or 31 days** (whichever is smaller). Because source blocks and the new compacted block must **coexist on disk** during compaction, disk usage can temporarily exceed `storage.tsdb.retention.size` until cleanup deletes the source blocks.

### 2.3 Out-of-Order Ingestion (`out_of_order_time_window`)

- Setting `out_of_order_time_window` (default `0s`) allows Prometheus (and Agent mode's WAL) to accept samples arriving earlier than the last appended sample for a series, within the configured duration window.
- Pair with `promtool tsdb analyze` to inspect churn, label-pair cardinality, and compaction efficiency, and `promtool tsdb create-blocks-from openmetrics` for historical backfilling (avoiding overly large backfill blocks that cause size retention to evict huge time ranges at once).

## 3. Architecture & Operational Guardrails

| Hazard                                                                | Root Cause                                                                                                                  | Guardrail                                                                                                           |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Disk fills to 100% despite `retention.size` set below volume capacity | Compaction temporarily holds both source and target blocks (up to 10% of retention / 31d) plus 2-hour WAL/chunks_head peaks | Size `storage.tsdb.retention.size` with generous headroom (e.g., 70-80% of volume) to absorb compaction + WAL peaks |
| Abrupt loss of days of history on minor size overshoot                | Huge compacted or backfilled block triggers whole-block eviction when size limit is crossed                                 | Keep backfill blocks small and monitor TSDB block sizes with `promtool tsdb list` / `promtool tsdb analyze`         |
| Corrupt backup restore from live `data/` snapshot                     | Copying `wal/`, `chunks_head/`, and `wbl/` mid-write without atomic snapshot                                                | Use the Prometheus HTTP snapshot API or exclude `wal/`, `chunks_head/`, and `wbl/` when taking non-atomic backups   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Storage -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/storage/)
- [Configuration -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/configuration/configuration/)
- [Command-Line Flags -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/command-line/prometheus/)
- [promtool -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/command-line/promtool/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Abrupt loss of days of history on minor size overshoot | Huge compacted or backfilled block triggers whole-block eviction when size limit is crossed | Keep backfill blocks small and monitor TSDB block sizes with `promtool tsdb list` / `promtool tsdb analyze` |
  | Corrupt backup restore from live `data/` snapshot | Copying `wal/`, `chunks_head/`, and `wbl/` mid-write without atomic snapshot | Use the Prometheus HTTP snapshot API or exclude `wal/`, `chunks_head/`, and `wbl/` when taking non-atomic backups |
