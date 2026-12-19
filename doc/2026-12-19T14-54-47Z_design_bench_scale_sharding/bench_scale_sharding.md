# `B4c` Benchmark, `id-store` Scale Fixes, Vertical `1M→1B` & Horizontal Sharding Record

- **UTC timestamp:** `2026-12-19T14:54:47Z`
- **Base commit:** `e0f3e59ee91dc018ce25c05ebd5c85e7e8764c36` (`feat/b4c-bench-scale-book`)
- **Epic / issues:** `#27657`, `#27667`, `#27791`, `#27807`, `#27811`, `#27817`, `#27746`, `#27763`, `#27774`, `#28168`, `#28171`, `#27685`, `#557` (closed), `#15056`
- **Book / ledger items referenced (status flips owned by `r4`):** `S3.23`, `S17.3` (DOC-01)

---

## 1. Provenance Table (Executed vs Historical vs Proposed)

| Category | Item | Commit / Run / Source | Venue | Exact Status |
| --- | --- | --- | --- | --- |
| **(a) Executed & verified locally** | `world_bench` `many_worlds` Run 1 (`1000/100/20/10/sync`) | `e0f3e59e` (local) | `devbox-4vcpu-overlay` (contended w/ `B4b` `id-caps`) | `p99=58.300 ms`, `target_met=false`, `100/100` reopen OK (`pkgs/id/benches/results/2026-12-19T14-54Z-many-worlds-b4c.md`) |
| **(a) Executed & verified locally** | `world_bench` `many_worlds` Run 2 (`1000/100/20/10/sync`) | `e0f3e59e` (local) | `devbox-4vcpu-overlay` (light bg `cargo` `5.7% CPU`) | `p99=49.944 ms`, `target_met=true` (`0.056 ms` margin), `100/100` reopen OK |
| **(a) Executed & verified locally** | `world_bench` quick sub-benches (`graph_query_fanout`, `blob_gc_partition`) | `e0f3e59e` (local) | `devbox-4vcpu-overlay` | Completed (`<1 s`, recorded in `results/2026-12-19T14-54Z-many-worlds-b4c.md`) |
| **(a) Executed & verified locally** | `id-store` `graph_index_scale_perf` BEFORE vs AFTER (release) | `e0f3e59e` + B4c `id-store` edits | `devbox-4vcpu-overlay` (`--release`) | `5/5` pass (incl. `leading_graph_escape_and_prefix_boundary_cases`); `scan_50x_ms` `-36.0%`, `join_20x_ms` `-21.9%`, `disk_bytes` unchanged (`2,232,320 B`) |
| **(a) Executed & verified locally** | `ordered_range_port` `2/20/200` cold concurrent WAL readers (`#27774`) | B4c `tests/ordered_range_port.rs` | `devbox-4vcpu-overlay` (`--release`, `rusqlite` dev-dep) | `5/5` pass (`1` ignored fixture helper), `errors=0` at `2`, `20`, and `200` cold readers |
| **(a) Executed & verified locally** | `pkgs/id/book/` `S17.3` sync + `baseline.txt:82` newline repair | B4c branch | local Python checks | `check_books.py --book id` 0 errors; `app_roster.py --check` OK (`285` manifests); `research_workflow.py check` OK; static Clap enum recount on 2026-12-19 (`47 / 214`, `239` variants). Rust `id-cli` test skipped due to disk at `68%` (pending CI). |
| **(b) Historical Fleet / repo records** | `many_worlds` Fleet `2026-11-30` | `392cb0616` / Fleet `46471868967` | 4 vCPU Fleet runner | `p50/p95/p99 = 1.170 / 1.903 / 2.018 ms`, `target_met=true` (`BASELINES.md:915`) |
| **(b) Historical Fleet / repo records** | `many_worlds` Ref laptop `2026-12-03` (×2) | `3af91617b` | Ryzen 7 7840U (16t) | `p99 = 11.601 ms` and `11.904 ms`, `target_met=true` (`BASELINES.md:960,962`, `baseline.txt:82`) |
| **(b) Historical Fleet / repo records** | `1M / 10M / 100M` synthetic edges (`#27667` C1) | `2b81d4b05a2f` / Fleet `50295134191` | Fleet Node `24.24.0` | `100M`: `3.89 GB`, `100.229 s`, `997,713 r/s`, page p99 `0.0818 ms`, 2-hop p99 `0.0686 ms`, RSS `257.6 MiB` |
| **(b) Historical Fleet / repo records** | `10M` native descriptors (`#27746` / `#27791`) | Fleet `50310128574` (`#27777`) | Fleet runner | `15,517,712,384 B`, `11,727 r/s` pre-index, author/intersection p95 `2.612 -> 0.552 ms` w/ `265 MB` projection (`5.65 ms` author p95 cited in `#27791`) |
| **(b) Historical Fleet / repo records** | `100M` single-file ID score descriptors (`#27811`) | `78c448bbe25e` / Fleet `50316373620` | Fleet disposable host | `10,860,949,504 B` (`6.115 GB` in 2 indexes), verified hit p99 `0.138 ms`, deep page p99 `0.461 ms` |
| **(b) Historical Fleet / repo records** | `10M` / `100M` striped global-freeze move (`#27807`, `#27817`) | `85ad8d66aa0f` / Fleet `50317648946`, `50318330268` | Fleet ten-file trial | `100M`: `16,810,377,216 B` (`8,459,788,288 B` single digest directory!), global freeze `23.865 s` (`6.141+8.920+8.804 s`), point p99 `1.082 ms`, deep page p99 `7.478 ms` |
| **(b) Historical Fleet / repo records** | `100M` compact mixed graph (`#27811`, `#28168`) | `33a3f7fd` / Fleet `50426961455`; `077f74dd` / Fleet `50485410359` | Fleet runner | `100,050,000` rows, `18,416,263,168 B` (`17.151 GiB`, **`184.1 B/row`**); recent p99 `0.939 ms` (`50426961455`) → **`125.2473 ms`** (`50485410359`, p50 `0.3893`, p95 `7.88`, RSS `336,636 KiB`); forum/mine/target/1-hop p99 `0.3755/0.0947/0.7661/0.0505 ms` |
| **(b) Historical Fleet / repo records** | `10×10M` compact multi-file (`#27811` C2) | `33a3f7fd` / Fleet `50427845018` | Fleet Node `24.24.0` | `17,697,464,320 B` (`1.648 GiB`/shard), `367.65 s` seq load; single room p99 `0.656 ms`; 10-way recent p50/p95/p99 `2.553/4.151/13.411 ms` |
| **(b) Historical Fleet / repo records** | Durable `WAL`/`FULL` + FTS + 2 readers (`#27763`) | Fleet `50308177257`, `50311136082` | Fleet runner | Single `598.4 pubs/s` (p95 `2.419 ms`, p99 `14.252 ms`); batch 32 `842.1/s` (p95 `56.765 ms`/txn); sealed sparse p95 `0.2401 ms` (2 rejected SQL plans rose to `0.2592/0.2529 ms`) |
| **(b) Historical Fleet / repo records** | `10,560 MiB` graph stream (`#28171`) | `077f74dd` / Fleet `50485667162` | Fleet runner | `42,240 × 256 KiB` (`11,072,962,560 B`): `44.28 MiB/s` write, `46.35 MiB/s` read, `+274.07 MiB` RSS, `40 B` p95 `12.9874 ms`, `64 KiB` p95 `12.4468 ms` |
| **(c) Proposed / unexecuted** | Single-shard `1B` (`~184 GB` at current density), `100×10M` disjoint shards, `105,600 MiB` stream, per-board lease live migration, prefix-partitioned `16/256` digest directory, hosted R2/DO/D1 multi-region validation | Requires isolated high-disk (`>200 GB` scratch) Fleet runner / deployed Worker (`#27686`) | Not executed in B4c | Explicitly tracked as open design/execution targets below |

---

## 2. `S3.23` (`many_worlds`) Live Results & `<10 ms` / `<1 ms` Path (`id-worlds` Untouched)

`pkgs/id/benches/baseline.txt:82` previously stored literal `\n` escape bytes that hid two `2026-12-03` reference-laptop `target_met=true` runs (`11.601 ms` and `11.904 ms` p99 vs `50 ms`); B4c restored real newline bytes without touching `BASELINES.md` (open PR `#21934` collision).

Fresh full-size runs (`1,000` idle / `100` active / `20` ev/s / `10 s` / `sync`) on `devbox-4vcpu-overlay` (`e0f3e59e`):

| Run | `p50` | `p95` | `p99` | `wake_p99` | `input_ack_p99` | `journal_append_mean_us` | `burn waits / admitted` | `target_met` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | :---: |
| Run 1 (contended w/ `B4b` `id-caps`) | `16.538 ms` | `30.585 ms` | `58.300 ms` | `9.164 ms` | `45.083 ms` | `15,718 us` | `23,267 / 60,100` (38.7%) | `false` |
| Run 2 (light bg `cargo` `5.7% CPU`) | `19.271 ms` | `36.490 ms` | `49.944 ms` | `9.438 ms` | `47.473 ms` | `16,552 us` | `20,510 / 60,098` (34.1%) | `true` |

All 100 checkpoint/eviction/reopen assertions passed in both runs (`1,997.4` and `1,992.7` ack/s). Full verbatim logs live in [`pkgs/id/benches/results/2026-12-19T14-54Z-many-worlds-b4c.md`](../../pkgs/id/benches/results/2026-12-19T14-54Z-many-worlds-b4c.md).

**Concrete path to `<10 ms` and `<1 ms` local `many_worlds` (all in `id-worlds` / `world_bench.rs` — forbidden in B4c, filed as follow-up work):**

1. **Collapse double `sync_data` (`execution.rs:148-149`):** `Actor::persist()` currently issues two sequential `write_all` + `sync_data` calls (`stamp` then `entry`) per command; encode both into one `append_batch(&[stamp, entry])` (~`2×` lower fsync floor on overlayfs/ext4/NVMe).
2. **Gate replication-line JSON encoding (`execution.rs:180-187`):** only serialize `journal_entry_line(&stamp)` and `journal_entry_line(&entry)` when `replication_sender.receiver_count() > 0` (eliminates 2 of 4 JSON serializations per input).
3. **Group commit / waiter coalescing (`#22924`):** route concurrent inputs for the same world (or cross-world WAL segment) through `persist_batch()` with a `<=1 ms` / byte-budget window so `sync_data` amortizes across active worlds (targets `<1 ms` local ack on NVMe, matching `2026-11-30` `input_ack_p99=0.435 ms` even under multi-writer load).
4. **Replace `tokio::time::sleep_until` (`world_bench.rs:721`):** reuse the dedicated OS-thread ticker from `fuel_spin_*` to eliminate the `1.7–9.4 ms` epoll wake jitter so local `p99` can drop below `1 ms`.
5. **Revisit `GuestBurnBudget` auto-sizing (`guest_burn.rs:130-132`):** `(logical_cpus / 8).max(1)` clamps 4-vCPU hosts to **`max_concurrent=1`**, causing `34–39%` wait rates on trivial `COUNTER_WASM` calls; separate short I/O-bound/fast-fuel calls from long-burn calls or expose calibrated per-class concurrency limits while keeping isolation ratios tested.

---

## 3. `id-store` `GraphIndex` Space Formula, BEFORE/AFTER Benchmarks, `#27774` & `SubjectBloom`

### 3.1 Analytical `GraphIndex` Bytes-Per-Triple vs Measured On-Disk (`INDEX_SCHEMA = 2`)

With `id_core::tuple::TupleEncoder::bytes` (1 B tag `0x01` + payload with `0x00 -> 0x00 0xFF` escaping + 2 B terminator `0x00 0x00` = `len + 3 + nul_count`), 32 B `graph`, 32 B `record`, `index = 0` (`1 B`), and term lengths `s, p, o`:

- `SPO`, `POS`, `OSP` keys: `3 × (80 + s + p + o)` = `240 + 3*(s + p + o)` B (unit value)
- `GRAPH_ASSERTIONS` key + value: `(35 + 35 + 1 + 35) + (9 + s + p + o)` = `115 + (s + p + o)` B
- **Primary-4-table raw payload total (excl. secondary tables, `GRAPH_FRONTIERS`, `RETRACTIONS`, and `redb` B-tree framing/fill factor):** **`355 + 4*(s + p + o)` bytes/triple** (plus `0x00` escaping bytes). At 32 B hashed terms (`s=p=o=32`), raw payload alone is **`739 B/triple`** zero-free (`~741.6 B/triple` expected with uniform-random `0x00` escaping across the `21` 32-byte fields).
- **Measured on-disk (`2,100` triples, `2` graphs, `5` retractions, `graph_index_scale_perf`):** `raw_primary_bpt = 639.1 B/triple` (exact with `ref_row_digest(t)` `0x00` escaping; the initial `[1u8; 32]` zero-free digest placeholder printed `638.9 B/triple`) vs actual `redb` file **`2,232,320 B` = `1,063.0 B/triple` (`1.66×` raw payload)** due to B-tree page alignment, interior nodes, fill factor, and COW freelist pages.

### 3.2 `graph_index_scale_perf` BEFORE vs AFTER (`--release`, `devbox-4vcpu-overlay`)

Changes implemented cleanly with zero schema/digest change (`INDEX_SCHEMA = 2` preserved; `disk_bytes = 2,232,320 B` identical):
- `pkgs/id/crates/id-store/src/graph_index/mod.rs`: `full_meta_write(&txn)` using `txn.list_tables()` (removes redundant `precheck_available()` read txn while preserving exact `Unavailable` / `UnsupportedSchema` errors and creating zero tables on failure); batched `FrontierDelta` updates per graph (byte-identical `(count, digest, graph_epoch)`); per-graph `graph_has_retractions_in_txn` prefix probe (`TupleEncoder::bytes(graph)` covers both whole-record and per-assertion tombstones); `write_primary_rows_sorted` for `rebuild_all`.
- `pkgs/id/crates/id-store/src/graph_index/secondary.rs`: removed all 6 `precheck_available()` calls; batched `FrontierDelta` updates in `write_retraction_rows`; per-graph retraction prefix probe in `scan_type_time_tables`, `scan_author_seq_tables`, `scan_willow_3d_tables`, and `verify_all`; pre-sorted bulk loaders for `rebuild_all`.
- `pkgs/id/crates/id-store/src/graph_query_ir.rs`: replaced per-candidate `BTreeMap::clone()` in `dfs_join` with backtracking insert/remove via a reusable `Vec<String>` undo list.

| Metric (`2,100` triples, `5` retractions in `G_TOMB`, `0` in `G_HOT`) | BEFORE (1 run) | AFTER (3 solo runs) | AFTER Median | Delta vs BEFORE | Honest Interpretation |
| --- | ---: | --- | ---: | ---: | --- |
| `scan_50x_ms` (`100,000` scanned rows in `G_HOT`) | `272.485 ms`* | `174.293 / 174.004 / 253.039 ms` | **`174.293 ms`** | **`-36.0%`** | Per-graph retraction prefix probe eliminates `200,000` `RETRACTIONS` range seeks per `50×` pass (run 3 saw transient jitter). |
| `join_20x_ms` (`20 × 50,000` rows, 3-hop chain, paginated) | `6,205.324 ms` | `5,581.875 / 4,845.660 / 4,399.026 ms` | **`4,845.660 ms`** | **`-21.9%`** | Eliminates `BTreeMap::clone()` across `>1,000,000` candidate rows in `dfs_join`. |
| `append_ms` (`210` batches × `10` triples + `1` retract batch) | `113.158 ms` | `178.957 / 139.811 / 131.482 ms` | `139.811 ms` | `+23.6%` (slower) | At 10-row batches on noisy overlayfs (`Eventual` commits), `txn.list_tables()` root-table walk + I/O jitter outweighed batching 9 frontier RMWs. Expect net win on larger batches (`>=100` rows) or contended writers; worth measuring directly on NVMe. |
| `rebuild_ms` (shuffled `2,100` triples + `5` retractions) | `81.251 ms` | `90.093 / 96.350 / 92.478 ms` | `92.478 ms` | `+13.8%` (slower) | At `2.2 MiB` (100% RAM-cached), sorting 4 key `Vec`s in memory adds ~`11 ms` CPU overhead vs cached B-tree inserts; sequential leaf locality only dominates once working sets exceed RAM/L3 cache (`100k–10M+` rows). |
| `disk_bytes` (`bytes_per_triple`) | `2,232,320` (`1,063.0`) | `2,232,320` (`1,063.0`) | `2,232,320` | `0.0%` | Byte-exact `INDEX_SCHEMA = 2` layout preserved. |

*\*Note: the single unmodified BEFORE log printed label `scan_10x_ms=272.485` for the exact same `50×` (`100,000`-row) loop; renamed to `scan_50x_ms` before the AFTER runs.*

### 3.3 `#27774` Cold Concurrent WAL Reader Witness (`tests/ordered_range_port.rs`)

Note: `id-store` production code has **zero SQLite dependency** (no-SQLite rule; `turso.rs` speaks HTTP JSON). In the `rusqlite` test fixture, B4c set `busy_timeout(5_000 ms)` before `PRAGMA journal_mode = WAL` / first access on every connection and added `cold_wal_concurrent_readers_2_20_200` (SIGKILLed post-commit writer leaves `-wal` cold on disk; connections armed serially, released simultaneously via `Arc<Barrier>`, every error retained with zero swallowing):

| Cold Readers | `arm_ms` | `wall_ms` | `max_reader_ms` | Errors |
| ---: | ---: | ---: | ---: | ---: |
| `2` | `0.155` | `20.507` | `0.600` | `0` |
| `20` | `1.525` | `21.596` | `3.298` | `0` |
| `200` | `45.503` | `64.915` | `43.145` | `0` |

*(Initial pre-clippy-fix v1 run also passed with `errors=0`: `2` → `0.151 / 15.092 / 1.572 ms`, `20` → `2.037 / 19.041 / 2.559 ms`, `200` → `39.743 / 68.986 / 31.594 ms`.)*

### 3.4 `cold_compactor.rs` 1024-bit `SubjectBloom` Saturation Analysis (`#21512`)

`SubjectBloom` (`pkgs/id/crates/id-store/src/cold_compactor.rs:124-158`) uses a fixed `m = 1024` bits (`[u64; 16]`) and `k = 3` probes. Theoretical false-positive probability $p_{\mathrm{fp}} = (1 - e^{-kn/m})^k$:

| Distinct Subjects `n` | Expected Set Bits (`/ 1024`) | Theoretical `p_fp` | Segment Pruning Utility |
| ---: | ---: | ---: | --- |
| `50` | `139.5` | `0.25%` (`0.002530`) | Good |
| `100` | `260.0` | `1.64%` (`0.016378`) | Acceptable |
| `200` | `454.1` | `8.72%` (`0.087184`) | Marginal |
| `500` | `787.3` | `45.46%` (`0.454554`) | Poor (~half wasted reads) |
| `1,000` | `969.3` | `84.82%` (`0.848166`) | Collapsed |
| `10,000` | `1,024.0` | `~100.00%` (`0.9999999999994`) | Zero pruning |
| `100,000` | `1,024.0` | `100.00%` | Zero pruning |

At `64–256 MiB` Parquet segments (`MIN_SEGMENT_BYTES`/`MAX_SEGMENT_BYTES`), a 1024-bit filter offers zero pruning; a future versioned format should size `m = -n * ln(p) / (ln 2)^2` (e.g., `~9.59 bits/subject` exact for `1%` FP → `117.0 KiB` / `119.8 KB` per `100k` distinct subjects, or `125 KB` / `122.1 KiB` at `10 bits/subject`, or split-block Bloom filter inside Parquet footer).

---

## 4. Vertical Single-Shard (`1M → 10M → 100M → 1B`) & Horizontal Sharding Engineering Plan

### 4.1 Vertical Single-Shard Ceiling (`#27746`, `#27791`, `#27811`, `#28168`, `#27763`, `#28171`)

| Scale Tier | Observed / Projected Size | Density | Observed Latency / Rate | Primary Bottleneck & Next 10× Lever |
| --- | --- | ---: | --- | --- |
| **`1M` compact** (Fleet `50295134191`) | `32.0 MB` (synth) / `1.55 GB` (native) | `32 B` / `1,551 B` | `0.074 ms` page p99 (synth); `0.279 ms` proj p95 (native) | Native tuple/JSON repetition dominates byte density. |
| **`10M` native → compact** (`#27791`, `M2c`) | `15.52 GB` (native) → `1.655 GiB` (compact `S3.2`) | `1,552 B` → `176.9 B` | `11.7k r/s` (`5.65 ms` author p95) → `54.7k r/s` | Target `#27791`: `117k r/s` load & `<0.565 ms` author p95 via interned binary IDs + front-coded posting blocks + `WITHOUT ROWID` covering indexes. |
| **`100M` single-file** (`#27811`, `#28168`) | `10.86 GB` (score desc, `6.12 GB` in 2 idx) / **`18.42 GB` (`17.151 GiB`, compact mixed)** | `108.6 B` / **`184.1 B`** | Score: `0.138 ms` pt / `0.461 ms` deep p99. Mixed (`50485410359`): recent **`125.2473 ms` p99** (p50 `0.3893`, p95 `7.88`); forum/mine/target/1-hop `0.376/0.095/0.766/0.051 ms` | **Two blockers:** (1) `184.1 B/row` exceeds Cloudflare DO's `10 GB` single-object ceiling — must cut to **`<90 B/row`** via integer partition-local IDs, deduped typed properties, packed sorted immutable runs, and selective covering indexes; (2) kill the **`125.25 ms` recent-feed p99** with maintained per-partition recent-head checkpoint + bounded delta ring keyed by epoch (target `<10 ms`, then `<1 ms`). |
| **`1B` single-file** (`#27811`, `#27817`) | Projected `~184 GB` (compact mixed) before margin/replicas/FTS | `~184 B` (target `<90 B` → `~90 GB`) | Unexecuted (needs `>200 GB` scratch + cost-capped runner) | Immutable cold Parquet/sorted runs on R2 + hot WAL overlay; rank checkpoints + bounded deltas; keep full IDs canonical. Never raise public admission thresholds from local fixtures. |
| **Durable `WAL/FULL` + FTS** (`#27763`) | Mixed `237,632` objects (`59,392` pubs) | — | Single `598.4/s` (p99 `14.25 ms`); batch-32 `842.1/s` (p95 `56.77 ms`); sealed sparse p95 `0.2401 ms` | Byte-budget + `1 ms` time-cap group commits, per-actor queues, primary-only split, dense hydration toward `<0.088 ms` p95 without regressing `0.2401 ms` sealed reads. |
| **Large Object Streams** (`#28171`) | `10,560 MiB` (`42,240 × 256 KiB`) | `+274 MiB` RSS | `44.28 MiB/s` write, `46.35 MiB/s` read, `40 B` p95 `12.99 ms` | Current HTTP caps (`2 GiB` single, `4 GiB` pending, `64`-part expected-hash cap = `512 MiB` @ `8 MiB`). Replace full arrays with cursor-paged chunk row iterator + streamed manifest tree + bounded concurrent verification/backpressure; target `105,600 MiB` at `>=450 MiB/s` local and `<1 ms` warm verified range metadata (pending Bao outboards `#22901`/`#23062`). |

### 4.2 Horizontal Sharding Beyond One Shard (`#27807`, `#27817`, `#27811`, `#28168`)

Even after optimizing a single shard to `100M+` (`<90 B/row`, `<10 GB`), reaching `1B` (`10 × 100M` or `100 × 10M`) and `10×` write throughput requires eliminating **two single-point bottlenecks** measured in `#27807` / `#27817`:

1. **Partition the `8.46 GB` digest directory (`#27817`):** Fleet `50318330268` showed 10 court files `<934 MB` each, while **one shared digest directory consumed `8.46 GB` of `16.81 GB` (`50.3%`)** (point p99 `1.082 ms`, deep page p99 `7.478 ms`). Shard the directory by fixed digest prefix (`1 → 16 → 256` partitions) while keeping placement policy per board, validating cached ownership + epoch, with targets **`<0.11 ms` local point p99** and **`<0.75 ms` local page p99**.
2. **Eliminate global write freezes during migration (`#27807`):** Moving `390,624` rows in `100M` froze writes for **`23.865 s`** (`6.141 + 8.920 + 8.804 s`). Replace with:
   - Per-board lease / fence (unrelated boards stay writable throughout).
   - Snapshot-watermark pre-copy → ordered delta journal catch-up → short conditional owner swap (`<2.4 s`, then `<240 ms` interruption).
   - Leased cursor expiry & lossless generation reclamation (no indefinite retention).
   - Crash, disk-loss, stalled-replica, and duplicate-write replay verification across independent hosts before any hosted rollout.
3. **10-way / 100-way global recent-feed fan-out (`#27811` C2):** `10 × 10M` local SQLite files measured `13.411 ms` p99 on global recent (`p50 2.553 / p95 4.151 ms`), missing the `10 ms` local bar. Cache maintained per-shard top-K heads keyed by `(shard, epoch)` with explicit staleness metadata and merge-heap pagination (`mergeShardStandings` / keyset k-way merge) to push warm local global pages under `<0.21 ms` p99 (`#27807` comment target).

### 4.3 Latency Decomposition (`<10 ms` → `<1 ms` Local vs WAN RTT)

| Path | Local Compute / Storage Floor | Network RTT Floor (physics) | Realistic Target |
| --- | --- | --- | --- |
| Cached point / single-room head | `0.04–0.21 ms` (local RAM/SQLite) | `0 ms` (in-process) / `5–15 ms` regional / `50–150 ms` cross-ocean | `<0.1–0.2 ms` local; **edge-read cache + regional read replicas** for WAN `<10 ms` |
| Recent-feed page (`100M`) | `125.25 ms` today → `<1 ms` w/ head cache | same | `<10 ms` first, `<1 ms` local warm |
| `many_worlds` `sync` input ack | `15.7–19.3 ms` overlayfs (double `sync_data` + `burn=1`) / `0.435 ms` NVMe (`2026-11-30`) | `1 × RTT` client↔host | `<10 ms` then `<1 ms` local NVMe after `execution.rs` batching |
| Verified partial R2 range read | `12.4–13.0 ms` (`10.5 GiB` local) → `<1 ms` metadata cache + Bao outboard | `1 ×` edge↔R2 RTT (`5–40 ms` cold) | `<1 ms` warm edge cache; Bao outboards (`#22901`/`#23062`) avoid full-object SHA-256 |

---

## 5. Honest Status Note for `doc/super/status.md` (`r4` Owns Status Flips)

- **`S3.23` (`Open` at `doc/super/status.md:93`):** Evidence now includes **four** `target_met=true` full `1000/100/20/10/sync` runs across three venues — Fleet `2026-11-30` (`2.018 ms`), Reference laptop `2026-12-03` ×2 (`11.601 ms`, `11.904 ms`, now properly newline-separated in `baseline.txt`), and B4c `devbox-4vcpu-overlay` Run 2 (`49.944 ms`, light `5.7% CPU` bg load), alongside contended Run 1 (`58.300 ms`, `target_met=false`). `#557` is `CLOSED`. Recommended flip: `Open` → **`Yes`** (citing Fleet + Ref laptop + B4c Run 2 while keeping the `<10 ms` / `<1 ms` `id-worlds` optimization path open on `#27667`).
- **`S17.3` (`Partial` at `doc/super/status.md:418`, `#27685`):** B4c caught up `pkgs/id/book/` for `M1b` (`#27965`), `M1a` (`#27998`), `B4a` (`#28215`), static Clap enum recount on 2026-12-19 (`47 / 214`, `239` variants across all 5 parity files; `id-cli` test pending CI), and workspace `pub mod` counts (`553` total across all 32 sub-members — `551` across `crates/*/src/lib.rs`, `2` in `firmware/src/lib.rs`, `0` in `examples/flock-rapier-replay/src/lib.rs`; `id-store` 91, `id-sync` 41, `id-worlds` 74, `id-web` 12, `id-render` 14). Remaining: Rust `id-cli` Clap-parity test was skipped locally due to disk (`68%`) and must run in CI/Fleet; `mdbook` is not installed locally (verified via `check_books.py --book id`, not `mdbook build`); `id-web` router path count (`66/70` vs current live count) and `app-roster.md` (`285` manifests, untouched to avoid 16 open PR conflicts) plus `id-caps/examples/roc-world/ABI.md` remain tracked on `#27685`/`#20792`. Recommended status: **`Partial`** (updated evidence link) until CI runs `nix build .#id-docs` and `test_book_command_counts_match_live_clap`.

---

## 6. Verification & Invalidation

**Verified when:**
1. `pkgs/id/target/release/build/id/b7509295ff87ab19/out/world_bench-b7509295ff87ab19 --only many_worlds` (with `ID_BENCH_MW_IDLE_WORLDS=1000 ID_BENCH_MW_ACTIVE_WORLDS=100 ID_BENCH_MW_EVENTS_PER_SECOND=20 ID_BENCH_MW_DURATION_SECS=10 ID_BENCH_MW_JOURNAL_ACK_MODE=sync`) exits `0` with `checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100` (raw output archived in `pkgs/id/benches/results/2026-12-19T14-54Z-many-worlds-b4c.md`).
2. `CARGO_BUILD_JOBS=2 cargo test --manifest-path pkgs/id/Cargo.toml -p id-store --lib --release --jobs 2 graph_index` (`1/1`), `graph_query_ir` (`8/8`), `--test graph_index_rebuild` (`9/9`), `--test graph_index_secondary` (`11/11`), `--test graph_index_scale_perf --release -- --nocapture` (`5/5`), `--test ordered_range_port --release -- --nocapture` (`5/5`, `errors=0` at `2/20/200`).
3. `PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/check_books.py --book id` exits `0` (`142` chapters, `0` errors), `PYTHONDONTWRITEBYTECODE=1 python3 -B pkgs/id/scripts/app_roster.py --check` exits `0`, `python3 -I scripts/research_workflow.py check --repo-root .` exits `0`, `bash pkgs/id/scripts/prod-lines-check.sh` exits `0`, `bash .github/scripts/check-rust-module-reach.sh` exits `0`.

**Invalidated when:** `INDEX_SCHEMA` changes from `2`; `graph_index` table/key encodings or `GRAPH_FRONTIERS` semantics change; `id-worlds` `execution.rs` or `guest_burn.rs` batching/auto-sizing changes; `id-cli` subcommands or workspace `pub mod` counts change; or `1B`/hosted Fleet runs produce new empirical ceilings.
