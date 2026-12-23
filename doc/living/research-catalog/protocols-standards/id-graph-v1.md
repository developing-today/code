# `id-graph/v1` Object Graph & Triple Index

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27667`, `#27690`, `#28444`, `#21508`
- **Related Entries:** [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`id-run-v1.md`](id-run-v1.md), [`id-leaderboard-v1.md`](id-leaderboard-v1.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

`id-graph/v1` defines content-addressed objects, typed links/triples, namespace binding/delegation leases, and bounded query primitives across local `redb` storage (`id-store`, pinned to `redb = "=5.0.1"` under the no-SQLite production rule; `turso.rs` speaks SQLite-over-HTTP JSON via the Turso pipeline endpoint, while `rusqlite` is dev-only for benchmark/test fixtures) and edge storage (D1/R2/DO).

## 2. Architecture / Mechanics / Specification

- **Distinct store ports** (verified by `pkgs/id/tests/store_port_boundary.rs`, `#9418`): seven compile-time `StorePort` seams with non-overlapping authority — `blob` (`id-store::store::StoreType`), `event` (`id-events::event_store::EventStore`), `world` (`id-worlds::world_store::FileJournal`), `sync` (`id-sync::envelope_outbox::Outbox`), `record` (`id-store::port_adapter::StoreProfile`), `message-stream` (`id-transport-nats::NatsStream`), and `transport` (`id-sync::protocol::MetaProtocol`).
- **Content-addressed blobs** via BLAKE3/`iroh-blobs` (`id-store::blob_object_store`, `id-store::content_store`) with chunked R2 `id.blob/v1` + HTTP `206 Range` streaming (`>= 1 GiB` in `<= 128 MiB`).
- **Graph triple index** wired into `id-store` (`graph_index/` on `redb` `INDEX_SCHEMA = 2` with 4 primary tables `SPO`/`POS`/`OSP`/`GRAPH_ASSERTIONS`, secondary tables, `GRAPH_FRONTIERS`, and `RETRACTIONS`, plus `graph_query_ir.rs`, `graph_live_feed.rs`, `graph_live_sub.rs`, and `graph_gc.rs`) with rebuild/verify tests, bounded Datalog, and single-pattern live IR.
- **Signed namespace leases** (`id.ns.binding/v1`, `id.ns.delegation/v1`) resolved via `id-store` (`namespace_binding_resolution.rs`, `namespace_registry.rs`, `namespace_stack.rs`, and `device_delegations.rs`).

## 3. State of the Art & Prior Art

Comparable to RDF/quad stores, Datomic/DataScript, ATProto repositories, and Ceramic/IPFS. Strengths: cryptographic provenance and unified local/hosted model. Gaps: general query language beyond bounded Datalog/single-pattern IR (`#27690`) and cross-shard fan-out.

## 4. Related Entities for Recursive Discovery

- Datalog evaluation & stratified negation
- SQL/PGQ property graph queries
- BM25 full-text search (FTS5)

## Supplemental: Relevance to `developing-today/code`

- See `doc/2026-12-19T14-54-47Z_design_bench_scale_sharding/bench_scale_sharding.md` and `doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/2026-12-18T12-50-00Z_design_m2c_graph_scaling.md`.
- `10,560 MiB` (`42,240 × 256 KiB`) graph stream (`#28171`, Fleet `50485667162` on `077f74dd`): `44.28 MiB/s` write, `46.35 MiB/s` read, `+274.07 MiB` RSS, `40 B` range p95 `12.9874 ms`, `64 KiB` range p95 `12.4468 ms`.
- Local `id-store` `GraphIndex` (`INDEX_SCHEMA = 2`, `graph_index_scale_perf`, `2,100` triples on `redb`): `2,232,320 B` on disk (`1,063.0 B/triple` vs `639.1 B/triple` raw primary payload), `scan_50x_ms` median `174.293 ms` (`-36.0%`), `join_20x_ms` median `4,845.660 ms` (`-21.9%`).
