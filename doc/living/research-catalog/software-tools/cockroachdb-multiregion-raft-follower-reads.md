# CockroachDB Multi-Region SQL: Survival Goals, `REGIONAL BY ROW` & Follower Reads

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

**CockroachDB** is a distributed, PostgreSQL-wire-compatible SQL database built on Raft-replicated 512 MiB key-value ranges. Operating CockroachDB across multiple geographic regions without blowing up commit latency requires choosing two orthogonal primitives deliberately per database and per table: **Survival Goals** (`ZONE` vs. `REGION`) and **Table Localities** (`REGIONAL BY TABLE`, `REGIONAL BY ROW`, `GLOBAL`), complemented by bounded-staleness **Follower Reads** (`AS OF SYSTEM TIME follower_read_timestamp()`) ([CockroachDB Multi-Region Overview](https://docs.cockroachlabs.com/docs/stable/multiregion-overview), [Multi-Region & Scale Cookbook](https://docs.cockroachlabs.com/docs/cookbook/order-management/multi-region-and-scale)).

## Verified Architecture & Design Matrix

### 1. Survival Goals (`ZONE` vs. `REGION`)

- **`SURVIVE ZONE FAILURE` (Default)**: Keeps all voting Raft replicas for a regional partition inside its home region across availability zones, delivering low local write latency because Raft quorum never crosses a WAN link. If the entire home region goes down, those partitions are unavailable until recovery ([Choosing a Multi-Region Configuration](https://docs.cockroachlabs.com/docs/stable/choosing-a-multi-region-configuration)).
- **`SURVIVE REGION FAILURE`**: Requires **at least 3 regions** and places voting replicas across regions so the database survives an entire cloud region outage. Every write pays cross-region Raft quorum RTT—Cockroach Labs explicitly advises choosing `REGION` only when surviving a full-region outage is business-critical ([Multi-Region & Scale Cookbook](https://docs.cockroachlabs.com/docs/cookbook/order-management/multi-region-and-scale)).
- **Super Regions & Per-Partition Failover**: Databases with `REGIONAL BY ROW` tables across many regions should configure **per-partition failover regions** via Zone Config Extensions (and optional **Super Regions** with explicit `SURVIVE ZONE/REGION FAILURE` overrides for data-domiciling compliance) rather than a single global `SECONDARY REGION` ([ALTER DATABASE](https://docs.cockroachlabs.com/docs/stable/alter-database), [Choosing a Multi-Region Configuration](https://docs.cockroachlabs.com/docs/stable/choosing-a-multi-region-configuration)).

### 2. Table Localities & Access Patterns

| Locality                          | Home Placement                                                                          | Read / Write Profile                                                                                       | Recommended Workload                                                                                         |
| --------------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **`REGIONAL BY TABLE`** (default) | Single home region for whole table                                                      | Low-latency single-region R/W; fast multi-region stale reads                                               | Region-local services or single-jurisdiction datasets                                                        |
| **`REGIONAL BY ROW`**             | Per-row home via `crdb_region` column (supports **auto-rehoming** on `UPDATE`/`UPSERT`) | Low-latency consistent R/W in each row's home region; locality-optimized searches on unique keys / `LIMIT` | Multi-region user/tenant records, data domiciling (EU/US), contended regional counters                       |
| **`GLOBAL`**                      | Non-blocking reads replicated to every region                                           | Low-latency fresh reads everywhere; **slow writes** (cross-region commit wait)                             | Non-regulated, read-mostly reference data (product catalogs, tax tables)—never hot counters or regulated PII |

### 3. Bounded-Staleness Follower Reads

- Queries that can tolerate a few seconds of staleness use `AS OF SYSTEM TIME follower_read_timestamp()` to serve reads from the nearest local Raft follower rather than routing across regions to the leaseholder, cutting cross-region read latency dramatically ([Multi-Region & Scale Cookbook](https://docs.cockroachlabs.com/docs/cookbook/order-management/multi-region-and-scale)).

## Failure Modes & Operational Guardrails

- **Accidental `GLOBAL` Hotspots**: Marking a write-heavy or contended table (such as inventory counters) `GLOBAL` multiplies commit latency and contention across all regions.
- **Data Domiciling Leaks**: Because `GLOBAL` tables replicate rows to every database region, never place jurisdiction-regulated records in `GLOBAL` tables; pin them with `REGIONAL BY ROW` + Super Regions ([Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)).
- **Foreign Keys & `crdb_region`**: Include `crdb_region` in foreign keys referencing `REGIONAL BY ROW` tables (unless auto-rehoming is enabled) to preserve local index lookups ([Regional Tables](https://docs.cockroachlabs.com/docs/stable/regional-tables)).

## Related Catalog Entries

- [SpiceDB, OpenFGA & Cedar ReBAC/ABAC Comparison (Starter Draft)](../protocols-standards/spicedb-openfga-cedar-rebac-abac-comparison.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)
- [Graph Sharding: 100M to 1B Nodes](../topics-concepts/graph-sharding-100m-to-1b.md)

## Sources

- [CockroachDB Docs — Multi-Region & Scale Cookbook](https://docs.cockroachlabs.com/docs/cookbook/order-management/multi-region-and-scale)
- [CockroachDB Docs — How to Choose a Multi-Region Configuration](https://docs.cockroachlabs.com/docs/stable/choosing-a-multi-region-configuration)
- [CockroachDB Docs — Regional Tables](https://docs.cockroachlabs.com/docs/stable/regional-tables)
- [CockroachDB Docs — ALTER DATABASE (Super Regions & Survival Goals)](https://docs.cockroachlabs.com/docs/stable/alter-database)
