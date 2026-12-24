---
slug: spicedb-zedtokens-vs-openfga-sqlite-for-id-and-launchpad-authz
title: "Comparing SpiceDB (ZedTokens) vs. OpenFGA (CNCF Incubating + SQLite) for id & Launchpad AuthZ"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - zanzibar-rebac-2026-spicedb-zedtokens-vs-openfga-cncf-incubating-and-pbac-2026.md
---

# Comparing `SpiceDB` (`ZedTokens`) vs. `OpenFGA` (CNCF Incubating + SQLite) for `id` & `Launchpad` AuthZ

## Starter Summary

Evaluates [`SpiceDB` (`ZedTokens` consistency) vs. `OpenFGA` (CNCF Incubating, SQLite/Postgres)](zanzibar-rebac-2026-spicedb-zedtokens-vs-openfga-cncf-incubating-and-pbac-2026.md) for fine-grained workspace sharing in `id` and `Launchpad`.

## Key Questions for `r2` Promotion

1. **Local Dev Ergonomics**: Test `OpenFGA` SQLite mode vs. `SpiceDB` in-memory/Postgres mode inside Nix devShells.
2. **Revocation Freshness**: Determine which `Launchpad` operations require strict `ZedToken`-equivalent read-after-write consistency.

## Primary Citations

- [Permit.io — `OpenFGA` vs. `SpiceDB` Comparison (Oct 29, 2026)](https://www.permit.io/blog/openfga-alternatives-fga-comparison)
