---
slug: openfga-vs-spicedb-authzen-eval-for-fleet-and-super
title: "Comparing OpenFGA (CNCF Incubating / AuthZen) vs. SpiceDB (ZedToken / Materialize) for Fleet & Super"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md
---

# Comparing `OpenFGA` (`CNCF Incubating` / `AuthZen`) vs. `SpiceDB` (`ZedToken` / `Materialize`) for `Fleet` & `Super`

## Starter Summary

Applies [`OpenFGA`'s CNCF Incubating status, `AuthZen` roadmap, and `SpiceDB` comparison](openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md) to finalize the ReBAC engine choice for `Fleet` and `Super`.

## Key Questions for `r2` Promotion

1. **Rust SDK Maturity**: Check official `OpenFGA` Rust SDK status vs. `SpiceDB` gRPC clients.
2. **CI AuthZ Gate**: Adopt `OpenFGA`-style continuous authorization unit tests in GitHub Actions regardless of chosen engine.

## Primary Citations

- [CNCF / Daily.dev — `OpenFGA` Becomes a CNCF Incubating Project](https://daily.dev/posts/openfga-becomes-a-cncf-incubating-project-h2sgysikw)
