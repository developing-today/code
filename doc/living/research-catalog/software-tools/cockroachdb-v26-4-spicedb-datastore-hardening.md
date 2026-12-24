---
slug: cockroachdb-v26-4-spicedb-datastore-hardening
title: "Hardening CockroachDB v26.4 (FIPS 140-3, RLS View Check & Auto-Indexed TTL) as a SpiceDB Datastore"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md
---

# Hardening `CockroachDB v26.4` (`FIPS 140-3`, RLS View Check & Auto-Indexed TTL) as a `SpiceDB` Datastore

## Starter Summary

Applies [`CockroachDB v26.1`–`v26.4` findings](cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md) to a hardened production cluster profile for `SpiceDB` and `super`.

## Key Questions for `r2` Promotion

1. **Cluster Settings Baseline**: Enforce `sql.auth.skip_underlying_view_privilege_checks.enabled = false`, Go 1.25 FIPS 140-3, and disabled preview flags.
2. **TTL & Encrypted Restore Drills**: Validate `v26.4` `WITH EXPERIMENTAL COPY` encrypted restores and auto-indexed TTL on expiring tokens/sessions.

## Primary Citations

- [CockroachDB Docs — What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4)
