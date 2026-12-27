---
slug: cockroachdb-closed-source-alternatives-postgres-spanner-yugabyte-for-fleet
title: "Evaluating Open-Source & GCP-Credit Alternatives to CockroachDB (PostgreSQL + CloudNativePG, Spanner, YugabyteDB) for Fleet & Super"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md
---

# Evaluating Open-Source & GCP-Credit Alternatives to `CockroachDB` (`PostgreSQL` + `CloudNativePG`, `Spanner`, `YugabyteDB`) for `Fleet` & `Super`

## Starter Summary

Follows up on [`CockroachDB` & `Pebble`'s December 2026 shift to private repositories](cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md) by benchmarking truly open-source self-hosted SQL (`PostgreSQL` + `CloudNativePG`, `YugabyteDB`) alongside GCP-credit-backed `Spanner`.

## Key Questions for `r2` Promotion

1. **Zero-Vendor-Lock DDL Subset**: Define a strict PostgreSQL SQL/migration subset portable across `PostgreSQL`, `CloudNativePG`, and `Spanner` PostgreSQL interface.
2. **Multi-Region Threshold**: Identify exact latency/RPO thresholds where `Fleet` actually needs multi-region Raft vs. single-region `CloudNativePG` + read replicas.

## Primary Citations

- [Cockroach Labs Docs — Supported Releases](https://docs.cockroachlabs.com/docs/releases)
