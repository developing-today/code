---
slug: cockroachdb-264-spiffe-identity-vs-spanner-for-fleet
title: "Comparing CockroachDB 26.4 SPIFFE Workload Identity vs. Google Spanner for Fleet Control Plane"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-262-to-264-skip-level-upgrades-spiffe-auth-lightweight-rpc-and-indexed-ttl-2026.md
---

# Comparing `CockroachDB 26.4` SPIFFE Workload Identity vs. Google Spanner for `Fleet` Control Plane

## Starter Summary

Compares [`CockroachDB 26.4` (SPIFFE X.509 SAN auth, indexed row-level TTL, `--use-new-rpc`)](cockroachdb-262-to-264-skip-level-upgrades-spiffe-auth-lightweight-rpc-and-indexed-ttl-2026.md) against managed Google Spanner for self-hosted vs. GCP-hosted `Fleet` state.

## Key Questions for `r2` Promotion

1. **License & Cost Floor**: Compare CockroachDB Enterprise/BSL terms against Spanner Free Trial / 100-PU instances on GCP credits.
2. **SPIFFE Integration**: Validate SPIRE -> CockroachDB `26.4` SAN SQL user mapping on `Talos Linux`.

## Primary Citations

- [Cockroach Labs — `CockroachDB 26.4` Release Blog (Nov 3, 2026)](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)
