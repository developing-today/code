# Eventual `Daft` `0.5.0` → `0.8.0-rc` (2025–Nov 2026): Flotilla Ray Engine, Swordfish Streaming Backpressure, `daft-lance` Split, Iceberg/Delta Interop, & Contrast vs. DeepSeek `SmallPond` (`3FS`) for Fleet & Atlas

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`#20785`)
- **Primary Upstream**: [`Eventual-Inc/Daft`](https://github.com/Eventual-Inc/Daft) ([releases](https://github.com/Eventual-Inc/Daft/releases), [2025 Year in Review](https://www.eventual.ai/blog/daft-2025-year-in-review), [Flotilla Roadmap `#4724`](https://github.com/Eventual-Inc/Daft/discussions/4724), [`v0.6.0` Discussion `#5138`](https://github.com/Eventual-Inc/Daft/discussions/5138), [Multimodal AI Benchmarks](https://www.eventual.ai/blog/benchmarks-for-multimodal-ai-workloads))
- **Direct Companion**: Pairs with Lane 4 `b227` [`deepseek-smallpond-2025-2026-partition-level-distributed-duckdb-ray-3fs-graysort-110tib-manual-repartition-adoption-reality-and-vs-ducklake-daft-and-cloudflare-r2-for-fleet-and-atlas-2026.md`](./deepseek-smallpond-2025-2026-partition-level-distributed-duckdb-ray-3fs-graysort-110tib-manual-repartition-adoption-reality-and-vs-ducklake-daft-and-cloudflare-r2-for-fleet-and-atlas-2026.md).
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

**Daft** (`Eventual-Inc/Daft`, Apache-2.0, Rust core with Python API) evolved rapidly through 2025 and 2026 from an Arrow-backed distributed dataframe into a dedicated **multimodal AI and lakehouse execution engine** spanning local streaming (**Swordfish**) and distributed Ray orchestration (**Flotilla**). Across 56 releases in 2025 and the `0.7.x` → `0.8.0-rc` cycle in 2026, four shifts define its current architecture:

1. **Flotilla (`v0.6.0`, Sep 2025) Overhauled Distributed Ray Execution**: Replaced the legacy Ray runner automatically under `DAFT_RUNNER=ray`, introducing worker affinity with pre-shuffle merge, UDF filter separation, Parquet count pushdown, async `await` scheduling (eliminating blocking `ray.get` calls), empty-scan short-circuiting, and Flight-based shuffle milestones.
2. **Swordfish Streaming Execution + Backpressure**: Instead of materializing whole partitions in memory or spilling through Ray's default 30%-RAM object store, Swordfish streams batches "in flight" with downstream-driven backpressure and dynamic per-operator batch sizing (`v0.7.0`, Dec 2025).
3. **Ecosystem Unbundling & Breaking `0.8.0-rc` Cleanup (Nov 2026)**: Removed Spark Connect support (`v0.7.0`), deprecated `@daft.udf` in favor of `@daft.func.batch`, extracted Lance integration out of core into the standalone `daft-lance` package, and upgraded AWS/Azure/GCS object-store client libraries.
4. **Sharp Architectural Split vs. DeepSeek `SmallPond`**: Where `SmallPond` bypasses memory pressure by staging intermediates on **3FS** (high-throughput distributed NVMe filesystem) with DuckDB compute, Daft keeps pipelines **filesystem-agnostic** (R2/S3/GCS/local) by bounding memory through Swordfish streaming backpressure.

---

## 2. Release Evolution (`v0.5.0` → `v0.8.0-rc`, 2025–2026)

| Release                 | Date         | Key Architectural & API Changes                                                                                                                                                                                                                                  |
| :---------------------- | :----------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.5.0`**            | May 31, 2025 | Renamed package `getdaft` → `daft` (`pip install daft`)                                                                                                                                                                                                          |
| **`v0.6.0`**            | Sep 4, 2025  | Shipped **Flotilla** (Distributed Engine V1.5) as default Ray runner (`use_legacy_ray_runner=True` escape hatch); cross join, sort-merge join, and pivot initially deferred ([`#5138`](https://github.com/Eventual-Inc/Daft/discussions/5138))                   |
| **`v0.7.0`**            | Dec 16, 2025 | Dynamic per-operator batching, lazy UDF workers, AI providers (OpenAI, Google, Transformers, experimental vLLM prefix caching), **removed Spark Connect support** ([Year in Review](https://www.eventual.ai/blog/daft-2025-year-in-review))                      |
| **`v0.7.22`–`v0.7.25`** | Aug–Sep 2026 | `read_blob`, `split_part`, `read_mcap` (robotics/physical AI), `single_file` kwarg for `write_parquet`, GIL release in `PyDaftFile` (`#7257`), Scarf telemetry shutdown segfault fix (`#7203`)                                                                   |
| **`v0.8.0-rc`**         | Nov 3, 2026  | Removed `@daft.udf` → `@daft.func.batch`; extracted `daft.io.lance` → `daft-lance`; upgraded AWS/Azure/GCS clients; signed 64-bit Iceberg snapshot IDs (`#7590`); SQL `NULL` semantics fix (`#7620`) ([Releases](https://github.com/Eventual-Inc/Daft/releases)) |

---

## 3. Execution Engine Design: Swordfish, Flotilla, & Multimodal Backpressure

### 3.1 Why Spark & Ray Data OOM on Multimodal Pipelines

In image/audio/video/embedding pipelines, a single row carries compressed pointers (URLs or blobs) that expand 10–100× upon decode/tensorization:

- **Spark**: Fuses sequential operators inside a task and decodes whole partitions (e.g., 100k JPEGs) before GPU inference unless globally throttled via `spark.sql.execution.arrow.maxRecordsPerBatch`.
- **Ray Data**: Similarly fuses ops by default; splitting stages into `map_batches` classes forces materialization through Ray's object store (30% of host RAM by default), adding serialization copies and disk spilling.
- **Daft Swordfish**: Keeps batches streaming in flight—e.g., feeding batch 1 (1,000 images) into GPU inference while batch 2 downloads/decodes—applying backpressure automatically when the GPU saturates and shrinking batch sizes on memory-heavy ops like `url_download` or `image_decode` ([Eventual AI Blog](https://www.eventual.ai/blog/benchmarks-for-multimodal-ai-workloads)).

### 3.2 Flotilla (Distributed Engine V1.5)

Flotilla redesigns Daft's Ray execution layer around four rules ([`#4724`](https://github.com/Eventual-Inc/Daft/discussions/4724)):

1. **Non-blocking scheduling**: Replace blocking `ray.get()` calls with `await` so the scheduler stays responsive under skewed multimodal workloads.
2. **Pre-shuffle merge & worker affinity**: Keep related partitions co-located before shuffle stages and push Parquet counts/filters past UDF boundaries.
3. **Zero-cost empty partitions**: Short-circuit empty scans directly into empty micropartitions carrying the output schema rather than spawning scheduler tasks.
4. **Flight-based shuffle path**: Moves beyond Ray object-store bottlenecks toward Apache Arrow Flight shuffles with task/node observability.

---

## 4. Comparative Matrix: Daft vs. DeepSeek `SmallPond` vs. Ray Data

| Dimension                             | Eventual `Daft` (`v0.6`–`v0.8.0-rc`)                                                                                  | DeepSeek `SmallPond`                                                                                     | Ray Data                                             |
| :------------------------------------ | :-------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- | :--------------------------------------------------- |
| **Compute Core**                      | Rust (Arrow) + Python UDFs (`@daft.func.batch`)                                                                       | DuckDB partitions + Python glue                                                                          | Python + Ray actors/tasks                            |
| **Distributed Coordinator**           | **Flotilla** on Ray Core (async `await`)                                                                              | Custom scheduler or optional Ray Core                                                                    | Ray Core                                             |
| **Intermediate Spill / Memory Model** | **Swordfish** streaming + backpressure + dynamic batching                                                             | **3FS** distributed NVMe filesystem ([`smallpond#4`](https://github.com/deepseek-ai/smallpond/issues/4)) | Ray object store (default 30% host RAM) + disk spill |
| **Storage Coupling**                  | Cloud-native object stores (S3, R2, GCS, Iceberg, Delta, `daft-lance`)                                                | Strongly coupled to `3FS` for large-scale intermediates                                                  | Object stores / POSIX / Ray object store             |
| **Multimodal & Physical AI**          | Built-in `embed_text`/`embed_image`, `read_blob`, `read_mcap`                                                         | Focused on tabular/SQL/GraySort-scale ETL                                                                | Strong Ray Train/Tune ecosystem integration          |
| **Observed/Claimed Perf**             | _Vendor claim_: 2–7× faster than Ray Data & 4–18× faster than Spark across audio/video/doc/image workloads (Oct 2025) | Proven on 110 TiB GraySort on `3FS` (see Lane 4 `b227`)                                                  | Sensitive to manual batch-size tuning to avoid OOMs  |

> **Evidence Note**: The `2–7×` vs. Ray Data and `4–18×` vs. Spark numbers are **vendor-published benchmarks** from Eventual AI ([Oct 2025 blog](https://www.eventual.ai/blog/benchmarks-for-multimodal-ai-workloads)). Re-run on target Fleet/homelab R2/GCS workloads before committing capacity.

---

## 5. Failure Modes & Operational Watchpoints

1. **Telemetry Segfault on Shutdown (`< v0.7.23`)**: Scarf telemetry triggered interpreter-shutdown segfaults (fixed in `#7203`); always disable telemetry in hermetic CI/Nix sandboxes and pin `>= 0.7.25` / `0.8.0`.
2. **Breaking `0.8.0` Surface**: Code using `@daft.udf`, `daft.io.lance`, or legacy `read_mcap(..., use_legacy_types=...)` breaks on `v0.8.0-rc`—migrate to `@daft.func.batch`, standalone `daft-lance`, and `output_format`.
3. **Cloud Object-Store Client Churn**: `v0.8.0-rc` upgrades AWS/Azure/GCS clients, requiring auth/endpoint regression testing against **Cloudflare R2** S3-compatible endpoints and signed GCS URLs.
4. **GIL Deadlocks in Custom File Hooks**: Fixed in `v0.7.22` (`#7257`) by releasing the Python GIL in `PyDaftFile`; watch custom Python UDFs performing synchronous I/O.

---

## 6. Sibling Research Links

- **DeepSeek `SmallPond` (`3FS` + DuckDB)**: [`deepseek-smallpond-2025-2026-partition-level-distributed-duckdb-ray-3fs-graysort-110tib-manual-repartition-adoption-reality-and-vs-ducklake-daft-and-cloudflare-r2-for-fleet-and-atlas-2026.md`](./deepseek-smallpond-2025-2026-partition-level-distributed-duckdb-ray-3fs-graysort-110tib-manual-repartition-adoption-reality-and-vs-ducklake-daft-and-cloudflare-r2-for-fleet-and-atlas-2026.md)
- **Lance / LanceDB Integration**: [`lancedb-and-lance-23-2025-2026-planar-layout-bitpacking-lancedb-c-namespace-and-r2-gcs-lakehouse-vs-qdrant-slatedb-and-ducklake-2026.md`](./lancedb-and-lance-23-2025-2026-planar-layout-bitpacking-lancedb-c-namespace-and-r2-gcs-lakehouse-vs-qdrant-slatedb-and-ducklake-2026.md)
- **DuckDB / DuckLake on R2**: [`duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md`](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
- **Cloudflare Basin & Iceberg REST Catalogs**: [`cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md`](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md) | [`lakekeeper-0153-rust-openfga-and-apache-polaris-191-2025-2026-iceberg-rest-catalogs-credential-vending-remote-signing-and-r2-gcs-vs-ducklake-for-fleet-and-atlas-2026.md`](./lakekeeper-0153-rust-openfga-and-apache-polaris-191-2025-2026-iceberg-rest-catalogs-credential-vending-remote-signing-and-r2-gcs-vs-ducklake-for-fleet-and-atlas-2026.md)

---

## 7. Actionable Lessons for Fleet, Atlas, & Cloudflare/R2

1. **Prefer Daft (Swordfish) Over SmallPond on R2/GCS Without `3FS`**: Unless a cluster runs dedicated `3FS`/RDMA NVMe scratch storage, Daft's streaming backpressure model fits Cloudflare R2 and GCS much more cleanly than SmallPond's filesystem-staged DuckDB partitions.
2. **Adopt `0.8.0` Conventions Early**: Standardize any new Fleet/Atlas ETL or embedding jobs on `@daft.func.batch` and external `daft-lance` (with telemetry disabled) rather than legacy `@daft.udf` or Spark Connect.
3. **Copy Backpressure + Empty-Scan Short-Circuiting**: For Atlas/Fleet internal Rust data pipelines, Flotilla's two simplest wins—non-blocking `await` scheduling and short-circuiting empty scans into zero-task empty micropartitions—directly reduce tail latency and scheduler churn.

---

## 8. Primary Sources

- `Eventual-Inc/Daft` Repository & Releases: <https://github.com/Eventual-Inc/Daft> | <https://github.com/Eventual-Inc/Daft/releases>
- Daft 2025 Year in Review: <https://www.eventual.ai/blog/daft-2025-year-in-review>
- Flotilla (Distributed Engine V1.5) Roadmap (`#4724`) & `v0.6.0` Release (`#5138`): <https://github.com/Eventual-Inc/Daft/discussions/4724> | <https://github.com/Eventual-Inc/Daft/discussions/5138>
- Eventual AI Multimodal Benchmarks (Spark, Ray Data, Daft): <https://www.eventual.ai/blog/benchmarks-for-multimodal-ai-workloads>
- DeepSeek `SmallPond` vs. Ray Data / Daft Discussion (`#4`): <https://github.com/deepseek-ai/smallpond/issues/4>
