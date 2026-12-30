---
slug: spicedb-embedded-mode-and-materialize-join-pattern-for-super
title: "Prototyping SpiceDB Embedded Mode & ZedToken-Anchored JOIN Filtering for Super & id"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - authzed-spicedb-v148-to-v156-and-materialize-ga-sep-2026-in-process-embedded-checks-composable-schemas-and-zedtoken-streams-2026.md
---

# Prototyping `SpiceDB` Embedded Mode & `ZedToken`-Anchored `JOIN` Filtering for `Super` & `id`

## Starter Summary

Applies [`SpiceDB v1.56.2+` (Embedded Mode, Composable Schemas, env-only DB secrets) and `Materialize`'s `ZedToken`-anchored JOIN pattern](authzed-spicedb-v148-to-v156-and-materialize-ga-sep-2026-in-process-embedded-checks-composable-schemas-and-zedtoken-streams-2026.md) to `Super` and `id`.

## Key Questions for `r2` Promotion

1. **Self-Hosted Watch Consumer**: Prototype a lightweight Watch-API projector into `PostgreSQL` to replicate Materialize's Authorization-as-a-JOIN pattern on self-hosted `SpiceDB`.
2. **Embedded Test Harness**: Replace mock AuthZ stubs in CI with `SpiceDB` in-process embedded mode.

## Primary Citations

- [AuthZed Changelog — September 2026 Release](https://authzed.com/changelog/september-2026-release)
