---
slug: spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026
title: "SpiceDB v1.52–v1.56.2 & AuthZed Materialize GA (Sep 2026): Query Planner, Composable Schemas, Embedded Checks, Caveat CVEs (CVE-2026-55866) & Spanner/CRDB Fixes"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet.md
  - cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md
---

# `SpiceDB` `v1.52`–`v1.56.2` & `AuthZed Materialize` GA (Sep 2026): Query Planner, Composable Schemas, Embedded Checks, Caveat CVEs (`CVE-2026-55866`) & `Spanner`/CRDB Fixes

## Summary

Across **2026**, AuthZed's open-source Google Zanzibar-inspired ReBAC engine **`SpiceDB`** (`v1.52` -> `v1.56.2`) shipped **Composable Schemas**, the **`self` keyword**, **`LookupResources` cycle detection** (`v1.52`), distributed **Query Planner dispatch** (`v1.53`), **Embedded Permission Checks** (`v1.56.0`), and **GA of `AuthZed Materialize`** (Sep 17, 2026) for accelerating `CheckPermission`, `CheckBulkPermissions`, `LookupResources`, and `LookupSubjects` over large resource graphs—alongside critical 2025–2026 security fixes for caveat evaluation (**`CVE-2026-55866`**) and CLI trace credential leaks (**`GHSA-jf7w-wx43-32gc`**).

## Architecture & Evolution

- **Schema & Query Engine Maturity (`v1.48` -> `v1.56.2`)**:
  - **Memory Safeguards & Expiring Relationships (`v1.48.0`, Dec 2025)**: Guardrails against unbounded memory consumption plus native expiring relationships.
  - **Composable Schemas & `self` (`Feb–Mar 2026`)**: Modularized large multi-service ReBAC schemas and simplified self-referencing permission rules, backed by stable **`zed v1.0.0`** CLI (Apr 2026).
  - **Distributed Query Planner & Cycle Detection (`v1.52`–`v1.53`)**: Added cycle detection in `LookupResources`, experimental unified schema storage, and distributed dispatch in the new query planner.
  - **`AuthZed Materialize` GA (Sep 17, 2026)**: Materialized permission indices (with Terraform support) for low-latency bulk checks and reverse-lookup queries on large datasets.
- **Datastore Hardening (`v1.56.2`, Sep 2026)**:
  - Fixed steady memory growth on read-heavy **CockroachDB** deployments, fixed **Spanner** garbage-collection window handling, and restored schema caching to reduce datastore round trips.

## Design Trade-Offs & Failure Modes

- **Caveat & Exclusion Edge-Case CVEs**: Multiple NVD/CVE advisories (`CVE-2025-49011`, `CVE-2025-64529`, `CVE-2025-65111`, and **`CVE-2026-55866`** affecting `1.34.0`–`1.54.x` where caveated checks could return unconditional permission) show that complex **caveats + arrows + exclusions** carry the highest correctness risk—always pin `>= v1.56.2` and write exhaustive `zed` YAML validation tests (`v1.52+`) for every caveated permission!
- **Credential Exposure in Traces (`GHSA-jf7w-wx43-32gc`)**: Passing datastore connection strings as CLI flags leaked credentials into traces prior to `v1.56.2`—always inject `SPICEDB_DATASTORE_CONN_URI` via environment variables.

## Cross-Platform, Wasm & Android Implications

- `SpiceDB` runs as a Go gRPC/HTTP service (with `authzed-go v1.11`, `authzed-py`, Node/TS, and Rust gRPC clients), keeping mobile/browser clients thin while enforcing consistent `ZedToken`-guarded ReBAC across `Super` and `Fleet`.

## Concrete Relevance to `developing-today/code`

- **`Super` & `Fleet` ReBAC**: Design **[a `SpiceDB v1.56.2+` ReBAC schema & PostgreSQL datastore deployment for `Super` & `Fleet`](spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `SpiceDB` `v1.48`–`v1.56.2` milestones (Composable Schemas, `self`, `zed v1.0.0`, `LookupResources` cycle detection, Query Planner dispatch, Embedded Permission Checks, `GHSA-jf7w-wx43-32gc`, CockroachDB memory & Spanner GC fixes), `AuthZed Materialize` GA (Sep 17, 2026), and `CVE-2026-55866` / `CVE-2025-65111` / `CVE-2025-64529` / `CVE-2025-49011` are verified from `authzed.com/changelog`, `authzed.com/changelog/september-2026-release`, `cve.org`, and `nvd.nist.gov`.

## Primary Citations

- [AuthZed — September 2026 Release (`Materialize` GA, `SpiceDB v1.56.2`, `GHSA-jf7w-wx43-32gc`, Sep 17, 2026)](https://authzed.com/changelog/september-2026-release)
- [AuthZed — Full 2025–2026 Changelog (`v1.46`–`v1.56`, Composable Schemas, Query Planner)](https://authzed.com/changelog)
- [CVE.org — `CVE-2026-55866` (`SpiceDB` `1.34.0`–`1.54.x` Caveat Unconditional Permission Bug, Sep 14, 2026)](https://www.cve.org/CVERecord?id=CVE-2026-55866&ref=revisit.tech)
- [NIST NVD — `SpiceDB` Historical Caveat & Exclusion Advisories (`2024`–`2025`)](https://nvd.nist.gov/vuln/search?resultType=records&cpeFilterMode=cpe&cpeName=cpe:2.3:a:authzed:spicedb:1.28.0:-:*:*:*:*:*:*)
