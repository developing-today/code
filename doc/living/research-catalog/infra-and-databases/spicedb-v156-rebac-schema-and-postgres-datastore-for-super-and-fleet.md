---
slug: spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet
title: "Designing a SpiceDB v1.56.2+ ReBAC Schema & PostgreSQL Datastore for Super and Fleet"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026.md
---

# Designing a `SpiceDB v1.56.2+` ReBAC Schema & PostgreSQL Datastore for `Super` and `Fleet`

## Starter Summary

Applies [`SpiceDB v1.56.2+` (Composable Schemas, `zed v1.0` YAML validation, env-var credential hygiene)](spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026.md) to multi-tenant workspace and agent permissions in `Super` and `Fleet`.

## Key Questions for `r2` Promotion

1. **Composable Schema & `ZedToken` Flow**: Model org -> workspace -> doc/agent permissions with `zed` YAML test suites covering all caveats.
2. **Datastore Choice**: Compare self-hosted PostgreSQL (`CloudNativePG`) vs. GCP Spanner datastore for `SpiceDB` after `CockroachDB`'s private-repo shift.

## Primary Citations

- [AuthZed — September 2026 Release](https://authzed.com/changelog/september-2026-release)
