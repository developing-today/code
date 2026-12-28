# Delta Lake (PVLDB 2020): ACID Table Storage Over Cloud Object Stores

- **Batch**: `21513-b241` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A319`-`A321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Architectural Premise

Armbrust et al. ("Delta Lake: High-Performance ACID Table Storage over Cloud Object Stores", PVLDB 13(12): 3411-3424, 2020) address the reliability and performance gap of raw cloud data lakes built on immutable object stores (S3, Azure Blob Storage, GCS). Rather than mutating objects in place or relying on an external metastore as the source of truth for every file, Delta Lake stores both immutable Parquet data objects (named with writer-generated GUIDs) and a forward-only transaction log inside the same table directory (`_delta_log/`).

## 2. Transaction Log and Action Model

The `_delta_log/` subdirectory holds monotonically numbered, zero-padded JSON commit files (`000000.json`, `000001.json`, ...). Each commit file records an ordered array of atomic actions that transition the table from version `r` to version `r + 1`:

| Action       | Responsibility                                                                                                                                                                                     |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `metaData`   | Replaces current table metadata: schema, partition columns, storage format, and configuration flags (such as append-only).                                                                         |
| `add`        | Adds an immutable data object path, size, modification timestamp, per-column statistics (record count, null counts, min/max values), and `dataChange` (`false` for pure compaction/rearrangement). |
| `remove`     | Logical tombstone marking a data file removed at a timestamp; physical deletion is deferred past a retention window to protect concurrent readers and time travel.                                 |
| `txn`        | Persists application-specific `(appId, version)` tokens so streaming sinks achieve idempotent, exactly-once commits across retries.                                                                |
| `protocol`   | Upgrades minimum reader and writer protocol versions required to safely access the table.                                                                                                          |
| `commitInfo` | Stores provenance and audit metadata (operation type, user/engine identifiers).                                                                                                                    |

## 3. Checkpointing and the Read Protocol

To bound metadata replay latency as commits accumulate, Delta Lake periodically compacts log history into Parquet checkpoint files inside `_delta_log/`, removing redundant action pairs (such as an `add` followed by an expired `remove`) and updating `_delta_log/_last_checkpoint`.

### Snapshot Reconstruction

1. Read `_delta_log/_last_checkpoint` (if present) to obtain the latest checkpoint version `c`.
2. Issue a lexicographic `LIST` on `_delta_log/` starting from `c` (or `0`) to discover subsequent `.json` and `.parquet` log files.
3. Reconcile checkpoint state plus incremental JSON commits up to `v_max` (or a caller-specified historical version `v_target` for time travel) to obtain the active file set and column statistics for predicate pushdown.

## 4. Optimistic Concurrency Control (OCC) Write Protocol

Delta Lake achieves serializable writes and snapshot isolation directly over object storage without a heavyweight central lock manager:

1. Read the current table version `r` via the read protocol.
2. Read snapshot data at version `r` if the operation is a conditional update, delete, or merge.
3. Write new immutable data objects with unique GUID filenames in parallel.
4. Construct commit file `_delta_log/{r+1}.json` containing `add`/`remove` actions and statistics.
5. Attempt an atomic `put-if-absent` write of `{r+1}.json`:
   - If the object store accepts the write, version `r + 1` commits atomically.
   - If another writer already created `{r+1}.json`, the commit fails; the writer checks whether the concurrent commit conflicts with its read predicates and either retries (reusing already-written data files when valid) or aborts.

Because commit throughput is bounded by the latency of atomic `put-if-absent` log writes, high concurrent write contention increases OCC retry rates.

## 5. Lakehouse Capabilities Enabled by the Log

- **Time Travel and Rollback**: Retaining tombstoned Parquet files and log history enables reproducible point-in-time queries and instant rollback.
- **Unified Streaming and Batch**: Streaming jobs can write low-latency small files and tail `_delta_log/` incrementally like a message bus, while background `OPTIMIZE` jobs coalesce small files (`dataChange = false`) without disrupting readers.
- **Z-Order Clustering**: `OPTIMIZE ... ZORDER BY (col_1, ..., col_k)` co-locates multidimensional values across files so per-file min/max statistics skip non-matching objects more effectively than hierarchical partitioning alone.
- **Safe Local SSD Caching**: Because both data files and log/checkpoint objects are immutable, compute nodes can cache them transparently on local NVMe/SSD storage.

## 6. Sources

- Armbrust et al., "Delta Lake: High-Performance ACID Table Storage over Cloud Object Stores", PVLDB 2020: https://www.vldb.org/pvldb/vol13/p3411-armbrust.pdf
- UC Berkeley Mirror of PVLDB 2020 Paper: https://people.eecs.berkeley.edu/~matei/papers/2020/vldb_delta_lake.pdf
  | Action | Responsibility |
  | --- | --- |
  | `metaData` | Replaces current table metadata: schema, partition columns, storage format, and configuration flags (such as append-only). |
  | `add` | Adds an immutable data object path, size, modification timestamp, per-column statistics (record count, null counts, min/max values), and `dataChange` (`false` for pure compaction/rearrangement). |
  | `remove` | Logical tombstone marking a data file removed at a timestamp; physical deletion is deferred past a retention window to protect concurrent readers and time travel. |
  | `txn` | Persists application-specific `(appId, version)` tokens so streaming sinks achieve idempotent, exactly-once commits across retries. |
  | `protocol` | Upgrades minimum reader and writer protocol versions required to safely access the table. |
  | `commitInfo` | Stores provenance and audit metadata (operation type, user/engine identifiers). |
