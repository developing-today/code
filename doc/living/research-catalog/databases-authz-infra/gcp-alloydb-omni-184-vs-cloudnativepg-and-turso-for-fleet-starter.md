---
title: "GCP AlloyDB Omni 18.4 vs. CloudNativePG & Turso Selection Matrix for Fleet (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "starter"
  - "gcp"
  - "alloydb-omni"
  - "turso"
  - "fleet"
---

# GCP AlloyDB Omni `18.4` vs. CloudNativePG & Turso Selection Matrix for `fleet` (Starter)

> **Status**: `r1` starter draft seeded from [GCP AlloyDB Omni (`18.3`–`18.4`, Operator `1.8.2`, Web UI GA) vs. Turso & CockroachDB (2026)](./gcp-alloydb-omni-184-operator-182-vs-turso-and-cockroachdb-2026.md).

## Problem Statement

Choosing between **GCP AlloyDB Omni `18.4`** (PostgreSQL 18 + TDE-integrated columnar engine + ScaNN + Web UI GA), **CloudNativePG `1.30`** (Apache 2.0 Postgres on Talos), and **Turso** (embedded/edge Rust SQLite) depends on HTAP query mix, vector indexing, and licensing ([AlloyDB Omni Release Notes](https://docs.cloud.google.com/alloydb/omni/docs/release-notes)).

## Starter Evaluation Plan

- Pin AlloyDB Omni Operator `>= 1.8.2` (`CVE-2026-54370`, `CVE-2026-54369`, `CVE-2026-6238` patched) when testing in GCP or GKE.
- Benchmark AlloyDB Omni's columnar engine + ScaNN index against CloudNativePG + `pgvector` and Turso `vector32`/DBSP on representative `atlas`/`fleet` queries.
