# SpiceDB (`v1.46.2`–`v1.56.1`, `2025`–`2026`), `spicedb-operator v1.27` & AuthZed Materialize GA: Zanzibar ReBAC at Scale

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [OpenFGA (CNCF Incubating) vs. SpiceDB & AuthZEN](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
  - [OpenFGA vs. SpiceDB AuthZEN Eval for `fleet` and `super`](./openfga-vs-spicedb-authzen-eval-for-fleet-and-super.md)
  - [Kanidm 1.12 OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
  - [Cedar Policy `v4.12` vs. OPA & SpiceDB](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
  - [Starter: SpiceDB `v1.56` Composable Schemas & Operator `v1.27` for `fleet` and `super`](./starter-spicedb-v156-composable-schemas-and-operator-v127-for-fleet-and-super-2026.md)

## 1. Executive Summary

Across late 2025 and 2026 (`v1.46.2` through `v1.56.1`), AuthZed's open-source Zanzibar implementation **SpiceDB** matured from a single-file schema engine into a composable, memory-bounded, Kubernetes-native ReBAC platform ([AuthZed Changelog](https://authzed.com/changelog)). Key milestones include **Expiring Relationships** and memory-exhaustion safeguards (`v1.48.0`), the `self` permission keyword and **Composable Schemas** (Feb–Mar 2026), **`zed v1.0.0`** stable CLI and YAML validation files (`v1.52.0`), **Experimental Unified Schema Storage** and a **distributed query planner** (`v1.53.0`), embedded permission checks and caveat security fixes (`v1.56.0`–`v1.56.1`), **`spicedb-operator v1.27.0`** (Sep 2026, lower memory footprint + CockroachDB rangefeeds for Watch API), and **AuthZed Materialize GA** (Sep 2026) for precomputed permission sets.

## 2. Release Evolution (`v1.46.2` → `v1.56.1`, Nov 2025–Sep 2026)

| Release                 | Date         | Verified Highlights ([AuthZed Changelog](https://authzed.com/changelog), [May 2026](https://authzed.com/changelog/may-2026-release))                                                                                                                                                   |
| :---------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v1.46.2`**           | Nov 2025     | Schema V2 library enhancements; `authzed-py v1.24.0` Materialize API support.                                                                                                                                                                                                          |
| **`v1.48.0`**           | Dec 2025     | Memory-exhaustion safeguards under heavy graph traversal; Expiring Relationships support.                                                                                                                                                                                              |
| **Feb–Mar 2026**        | Q1 2026      | `self` keyword in permissions (simplifying subject-self checks); **Composable Schemas** + `zed` composable validation; exported schema diffing/reflection types.                                                                                                                       |
| **`v1.52.0`**           | Apr 2026     | YAML validation file support; **`zed v1.0.0`** stable CLI; `authzed-go v1.9.0` affected-permissions reporting on schema changes.                                                                                                                                                       |
| **`v1.53.0`**           | May 2026     | **Experimental Unified Schema Storage** (`--experimental-schema-mode`: stores whole schema as one record for faster loads via staged rolling restarts); experimental **distributed query planner** with cross-node dispatch, caching, and query simplification.                        |
| **`v1.56.0`–`v1.56.1`** | Jul–Aug 2026 | Embedded permission checks; security fix for permission checks with caveats; MySQL case-sensitive identifiers; reliable Watch checkpoints; MemDB & Postgres read-replica correctness fixes; `spicedb-dev` AI plugin gains OpenFGA and Oso Cloud migration tooling.                     |
| **Sep 2026**            | Sep 2026     | **AuthZed Materialize GA** (AuthZed Dedicated) + `spicedb-operator v1.27.0` ([GitHub Releases](https://github.com/authzed/spicedb-operator/releases)) with major memory reduction, configurable `PodDisruptionBudget`, explicit secret refs, and CockroachDB rangefeeds for Watch API. |

## 3. Architecture, Datastores & Trade-Offs

- **Datastore Matrix**: SpiceDB supports PostgreSQL (best fit for single-region / homelab Talos + CloudNativePG), CockroachDB (multi-region active-active with rangefeeds powering the Watch API in `spicedb-operator` `#413`), Google Cloud Spanner, and MySQL.
- **ZedTokens & New-Enemy Protection**: SpiceDB enforces Zanzibar consistency guarantees (`minimize_latency`, `at_least_as_fresh`, `at_exact_snapshot`, `fully_consistent`) via opaque ZedTokens—preventing stale-ACL privilege leaks when a revocation and a content edit race.
- **Composable Schemas & Unified Storage**: Large multi-service monorepos (like `developing-today/code`) previously struggled with monolithic `.zed` files and per-definition datastore reads; composable schemas split ownership across modules while `v1.53.0`'s unified schema record collapses load latency (still opt-in/experimental as of May–Sep 2026).
- **AuthZed Materialize**: Materializes reverse-index permission sets for high-throughput search/RAG filtering (e.g., filtering Postgres/vector results by authorized document IDs), with `authzed-go v1.10.0` exposing snapshot revisions on `DownloadPermissionSetsResponse`. Note that Materialize GA is an AuthZed Dedicated (commercial) offering, whereas self-hosted SpiceDB relies on `LookupResources` / `CheckBulkPermissions` + Watch-fed local caches.

## 4. Failure Modes & Operational Guardrails

- **Caveat Security Hygiene**: `v1.56.0` shipped a security fix for caveat-bearing permission checks—always pin `>= v1.56.1` (and track Sep 2026 security patches) when using CEL caveats.
- **Experimental Flags in Production**: Keep `--experimental-schema-mode` and the new distributed query planner (`v1.53.0`) in staging until AuthZed graduates them out of experimental status.
- **Operator Secret Conflicts**: Older `spicedb-operator` releases crashed on multi-secret clusters; use `v1.27.0+` (which fixes multi-secret adoption via per-role label keys `#417` and cuts operator RAM).

## 5. Concrete Relevance to `developing-today/code`

- **`fleet` & `super` Multi-Tenant ReBAC**: Deploy SpiceDB `v1.56.1+` via `spicedb-operator v1.27.0` on Talos/Kubernetes backed by CloudNativePG (homelab) or CockroachDB/Spanner (cloud), using **Composable Schemas** so `id`, `fleet`, `super`, and `launchpad` own separate `.zed` schema fragments validated in CI with `zed v1.0.0` YAML validation files.
- **Expiring Relationships (`v1.48+`)**: Directly models time-bounded break-glass SSH/homelab access or temporary delegation grants without background cleanup cron jobs.
