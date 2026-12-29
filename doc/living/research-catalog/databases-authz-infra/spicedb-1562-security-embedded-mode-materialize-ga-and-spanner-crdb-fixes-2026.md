# AuthZed SpiceDB v1.54–v1.56.2 & Materialize GA: Embedded Mode, GHSA-jf7w-wx43-32gc & Datastore Fixes (Late 2026 Refresh)

- **Slug**: `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026`
- **Category**: Fine-Grained Authorization (ReBAC / Zanzibar) & Distributed Datastores
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [SpiceDB v1.56.2 Trace Hygiene & Embedded Mode Evaluation for Fleet Starter](./spicedb-1562-trace-hygiene-and-embedded-mode-for-fleet-starter.md)
  - [SpiceDB v1.46–v1.56 Composable Schemas, Unified Storage & Materialize GA (2026)](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)
  - [SpiceDB 1.56.2 Hygiene & OpenFGA AuthZEN Gap Audit Starter](./spicedb-1562-hygiene-and-openfga-authzen-gap-audit-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **March–September 2026**, **AuthZed** hardened **SpiceDB** (`v1.52` through `v1.56.2`) and brought **AuthZed Materialize** to **General Availability** on September 17, 2026 (with Terraform/OpenTofu `v0.7.0` support) ([AuthZed Sep 2026 Release](https://authzed.com/changelog/september-2026-release), [AuthZed Changelog](https://authzed.com/changelog)). Materialize pre-computes selected transitive relationship subgraphs to keep `CheckPermission`, `CheckBulkPermissions`, `LookupResources`, and `LookupSubjects` latency flat at enterprise and AI-agent scale ([SpiceDB Caveats & Materialize](https://authzed.com/blog/top-three-caveat-use-cases)). Equally critical for self-hosted operators are **`v1.56.0`'s in-process embedded permission-check mode**, **`v1.56.2`'s trace credential-leak fix (`GHSA-jf7w-wx43-32gc`)**, and datastore fixes for CockroachDB memory growth and Spanner garbage-collection windows.

## 2. 2026 Release Highlights & Security Advisories

| Release / Feature                         | Details                                                                                                                                                                                                                                                                                                 | Action Required for Operators                                                                                                                                            |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **AuthZed Materialize GA (Sep 17, 2026)** | Pre-computes selected transitive relationships; GA on AuthZed Dedicated; Terraform/OpenTofu provider `v0.7.0` ([AuthZed Sep 2026](https://authzed.com/changelog/september-2026-release))                                                                                                                | Commercial/Dedicated offering—self-hosted SpiceDB clusters rely on schema caching + Query Planner rather than Materialize                                                |
| **`GHSA-jf7w-wx43-32gc` (`v1.56.2`)**     | Collecting SpiceDB traces while passing the datastore connection string via CLI args could leak connection strings & credentials into traces; **env vars not affected** ([AuthZed Sep 2026](https://authzed.com/changelog/september-2026-release))                                                      | Upgrade to **`>= v1.56.2`**, pass datastore URIs exclusively via environment variables / Kubernetes Secrets, and rotate credentials if CLI flags + tracing were combined |
| **Caveat Security Fix (`v1.54.0`)**       | Security fix for permission checks using CEL caveats + case-sensitive MySQL identifiers + more reliable Watch checkpoints ([AuthZed Changelog](https://authzed.com/changelog))                                                                                                                          | Do not run `< v1.54.0` when using IP allowlists, time-bound, or session-bound CEL caveats                                                                                |
| **Embedded Mode (`v1.56.0`)**             | In-process embedded SpiceDB permission checks + Operator `v1.26.0` configurable `PodDisruptionBudget` & `v1.26.1`/`v1.27.0` accurate rollout status ([AuthZed Changelog](https://authzed.com/changelog))                                                                                                | Enables zero-network-hop unit/integration testing or single-binary Go services without an external gRPC sidecar                                                          |
| **Datastore Fixes (`v1.56.2`)**           | Stopped steady CockroachDB memory growth on read-heavy workloads; restored schema caching (fewer DB trips + fixed cache metrics); Spanner GC window respected; MemDB revision consistency; distant-region readiness timeouts ([AuthZed Sep 2026](https://authzed.com/changelog/september-2026-release)) | Essential upgrade for CockroachDB- or Spanner-backed clusters                                                                                                            |
| **Clients & Tooling**                     | `authzed-go v1.11.0` resumable batched relationship deletes; `zed v1.2.1` redaction fix; `spicedb-dev` AI plugin with Oso Cloud & OpenFGA migration helpers ([AuthZed Sep 2026](https://authzed.com/changelog/september-2026-release), [AuthZed Changelog](https://authzed.com/changelog))              | Use batched resumable deletes for large tenant offboarding                                                                                                               |

## 3. Trade-Offs & Failure Modes

- **CLI Flags vs. Env Vars for Secrets**: `GHSA-jf7w-wx43-32gc` is a textbook reminder never to pass database URIs as CLI flags in Kubernetes manifests or Nix systemd units—tracing and process-table inspection both capture `argv`.
- **Managed Materialize vs. Self-Hosted OSS**: AuthZed Materialize is GA on AuthZed Dedicated (with an internal Terraform resource version without compatibility guarantees yet), meaning self-hosted OSS SpiceDB deployments should rely on shallow schemas, `v1.56.2` restored schema caching, and the evolving distributed Query Planner.

## 4. Concrete Relevance to `developing-today/code` (`fleet`, `super` & `id`)

- **Hardened Self-Hosted SpiceDB Deployment**: Pin SpiceDB **`>= v1.56.2`** and SpiceDB Operator **`>= v1.27.0`** with `PodDisruptionBudget` enabled, injecting datastore credentials strictly via env vars (`SPICEDB_DATASTORE_CONN_URI`)—never CLI flags.
- **Fast Local & CI AuthZ Testing**: Use `v1.56.0+` **embedded mode** (and `v1.52+` YAML validation files + `zed` CLI) to run deterministic ReBAC schema tests in CI without spinning up Postgres or CockroachDB containers.

## 5. Verification & Epistemic Notes

- **Verified Facts**: AuthZed Materialize GA (Sep 17, 2026), Terraform/OpenTofu `v0.7.0`, `GHSA-jf7w-wx43-32gc` (`v1.56.2` CLI-arg trace leak, env vars unaffected), CockroachDB memory-growth fix, schema-caching fix, Spanner GC window fix, MemDB revision consistency, Operator `v1.26.0`/`v1.26.1`/`v1.27.0`, `v1.56.0` embedded mode, `v1.54.0` caveat security fix, `authzed-go v1.11.0`, and `zed v1.2.1` are verified directly from `authzed.com/changelog`.
