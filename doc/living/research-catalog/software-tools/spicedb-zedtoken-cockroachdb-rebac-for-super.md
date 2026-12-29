---
slug: spicedb-zedtoken-cockroachdb-rebac-for-super
title: "Designing SpiceDB (ZedToken + CEL Caveats + Watch API) ReBAC for super & launchpad"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - spicedb-authzed-vs-openfga-permify-zanzibar-rebac-2026.md
---

# Designing `SpiceDB` (`ZedToken` + CEL Caveats + `Watch API`) ReBAC for `super` & `launchpad`

## Starter Summary

Applies [2026 Zanzibar ReBAC findings (`SpiceDB` vs. `OpenFGA`)](spicedb-authzed-vs-openfga-permify-zanzibar-rebac-2026.md) to a concrete schema, `ZedToken` propagation contract, and `Watch API` search-index sync design for `super` and `launchpad`.

## Key Questions for `r2` Promotion

1. **Schema & Caveats**: Model workspaces, documents, API keys, and time-bounded share links using SpiceDB relations, permissions, and CEL caveats.
2. **`ZedToken` Storage**: Define where `ZedToken`s are persisted per resource row to eliminate New-Enemy staleness without paying full-consistency latency on every read.

## Primary Citations

- [AuthZed Docs — Google Zanzibar Concepts](https://authzed.com/docs/spicedb/concepts/zanzibar)
