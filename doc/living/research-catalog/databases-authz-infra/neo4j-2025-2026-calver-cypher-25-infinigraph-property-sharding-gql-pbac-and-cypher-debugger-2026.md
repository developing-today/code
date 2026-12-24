---
slug: neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026
title: "Neo4j (2025–2026 CalVer, 2025.06–2026.11): Cypher 25, ISO GQL Alignment, Infinigraph Property Sharding, Native PBAC/ABAC & Server-Side Cypher Debugger"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - neo4j-infinigraph-and-pbac-vs-spanner-graph-for-atlas.md
  - cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md
---

# `Neo4j` (`2025`–`2026` CalVer, `2025.06`–`2026.11`): `Cypher 25`, `ISO GQL` Alignment, `Infinigraph` Property Sharding, Native `PBAC`/`ABAC` & Server-Side Cypher Debugger

## Summary

Moving to **Calendar Versioning (`2025.xx` / `2026.xx`)**, **`Neo4j`** spent 2025–2026 aligning **`Cypher 25`** with the **`ISO GQL`** standard (defaulting error formats to `gql`, adding `IS LABELED` predicates and `PATH [...]` construction), introducing **Property Sharding (`Infinigraph`)** for horizontal scale beyond single-server graphs, adding **Property-Based Access Control (`PBAC` / `ABAC`)** (`abac.native.user_tags()`, `coll.hasAnyOf`), combining **`MATCH ... SEARCH`** for native **Vector + Fulltext** hybrid graph traversal, and shipping a **server-side Cypher Debugger**.

## Architecture & Key Capabilities (`2025.06`–`2026.11`)

- **Horizontal Scale & Cluster Internals**:
  - **Property Sharding (`Infinigraph`)** complements Composite Databases and Fabric, decoupling large property payloads from topology traversal across cluster nodes (`neo4j.com/docs/operations-manual/current/changes-2025-2026/`).
  - Cluster membership and metadata discovery run on internal **CRDT gossip** (`internal.discovery.crdt.*`), with quorum-committed **Primary** servers and asynchronously replicated **Secondary** read replicas.
  - `Neo4j 2026.11` hardened `neo4j-admin database backup --type=AUTO` to verify the parent differential backup and full chain integrity before writing new differentials.
- **`Cypher 25`, `ISO GQL`, Hybrid Search & `PBAC` (`Neo4j 2026 Changelog`)**:
  - **GQL Alignment**: `--error-format` defaulted to `gql` (`2025.06`); added `IS LABELED` / `IS NOT LABELED`, Path Value Construction (`PATH [node, relationship, node2]`), path concatenation, and `@annotation(...)` query annotations.
  - **Parallel & Hybrid Execution**: Parallel runtime now executes `CALL { ... } IN CONCURRENT TRANSACTIONS` (with `ON ERROR`, `DISJOINT BY`, and `SHOW TRANSACTIONS currentQueryProgress` snapshots); complex `MATCH` patterns now compose directly with **`SEARCH` (`VECTOR` and `FULLTEXT`)**.
  - **Built-In `PBAC` / `ABAC` & Debugger**: Rules evaluate `abac.native.user_tags()` / `abac.plugin.user_tags()` against node properties via `IN` and `coll.hasAnyOf`; **`CYPHER debugSession=attach`** (`GRANT DEBUG ON DBMS`) enables live operator breakpoints and row-by-row stepping on slotted and pipelined runtimes.

## Design Trade-Offs & Failure Modes

- **Enterprise Feature Gating**: Key scale and governance features—Property Sharding (`Infinigraph`), clustering, `PBAC`/`ABAC` fine-grained access control, `GRANT DEBUG`, and `neo4j-admin` differential backups—are **Enterprise Edition** features (Cypher Shell in 2026 even surfaces expiring Enterprise license warnings), making self-hosted Community Edition far more limited than `YugabyteDB` or embedded Rust graphs.
- **JVM Footprint & Sharded Ordering Bugs**: Neo4j's JVM heap/page-cache requirements remain heavy for homelab nodes, and the 2026 changelog notes early sharded-property-database row-ordering bugs in pipelined `OrderedUnion` plans that required patching.

## Concrete Relevance to `developing-today/code`

- **Graph Engine & AuthZ Trade-Offs**: Evaluate **[`Neo4j Infinigraph` + native `PBAC` vs. `Spanner Graph` (`ISO GQL`) and embedded Rust graphs for `Atlas` & `Super`](neo4j-infinigraph-and-pbac-vs-spanner-graph-for-atlas.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Neo4j `2025.06`–`2026.11` CalVer changes (`--error-format gql`, `2026.11` `--type=AUTO` full backup-chain verification, `internal.discovery.crdt.*` gossip, `Infinigraph` property sharding, Primary/Secondary replication) and `2026` changelog additions (`CALL ... IN CONCURRENT TRANSACTIONS` in parallel runtime, server-side Cypher Debugger + `GRANT DEBUG`, `abac.native.user_tags()`/`coll.hasAnyOf` PBAC, `MATCH ... SEARCH` VECTOR/FULLTEXT, `IS LABELED`, `PATH [...]`, `Secrets`, `CVE-2026-8484` `jansi` removal) are verified directly from `neo4j.com` and `github.com/neo4j/neo4j/wiki/Neo4j-2026-changelog`.

## Primary Citations

- [Neo4j Operations Manual — Changes in `Neo4j 2025–2026` Series (`Infinigraph`, CRDT Discovery, `2026.11` Backups)](https://neo4j.com/docs/operations-manual/current/changes-2025-2026/)
- [GitHub — `neo4j/neo4j` Wiki: `Neo4j 2026` Changelog (`Cypher 25`, `GQL`, `PBAC`, Cypher Debugger, Hybrid `SEARCH`)](https://github.com/neo4j/neo4j/wiki/Neo4j-2026-changelog)
