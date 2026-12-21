# `id-graph/v1` Object Graph & Triple Index

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27667`, `#27690`, `#28444`, `#21508`
- **Related Entries:** [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`id-run-v1.md`](id-run-v1.md), [`id-leaderboard-v1.md`](id-leaderboard-v1.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`id-graph/v1` defines content-addressed objects, typed links/triples, namespace binding/delegation leases, and bounded query primitives across local SQLite (`id-store`) and edge storage (D1/R2/DO).

## 2. Architecture / Mechanics / Specification

- Distinct store ports (verified by `pkgs/id/tests/store_port_boundary.rs`).
- Content-addressed blobs via BLAKE3/iroh-blobs with chunked R2 `id.blob/v1` + HTTP `206 Range` streaming (`>= 1 GiB` in `<= 128 MiB`).
- Graph triple index wired into `id-store` with rebuild/verify tests, bounded Datalog, and single-pattern live IR.
- Signed namespace leases (`id.ns.binding/v1`, `id.ns.delegation/v1`).

## 3. State of the Art & Prior Art

Comparable to RDF/quad stores, Datomic/DataScript, ATProto repositories, and Ceramic/IPFS. Strengths: cryptographic provenance and unified local/hosted model. Gaps: general query language beyond bounded Datalog/single-pattern IR (`#27690`) and cross-shard fan-out.

## 4. Related Entities for Recursive Discovery

- Datalog evaluation & stratified negation
- SQL/PGQ property graph queries
- BM25 full-text search (FTS5)

## Supplemental: Relevance to `developing-today/code`

- See `doc/2026-12-19T14-54-47Z_design_bench_scale_sharding/bench_scale_sharding.md` and `doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/`.
- Warm lookup p95 measured `0.0085 ms`, cold `1.4 ms`; verified 40-byte graph range p95 `11.987 ms` (`#27692`).
