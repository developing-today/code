---
slug: zanzibar-rebac-2026-spicedb-zedtokens-vs-openfga-cncf-incubating-and-pbac-2026
title: "Zanzibar ReBAC in 2026: AuthZed SpiceDB (ZedTokens Consistency) vs. OpenFGA (CNCF Incubating) vs. Stateless PBAC (Cerbos, Cedar, OPA)"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spicedb-zedtokens-vs-openfga-sqlite-for-id-and-launchpad-authz.md
---

# Zanzibar ReBAC in 2026: `AuthZed` `SpiceDB` (`ZedTokens` Consistency) vs. `OpenFGA` (CNCF Incubating) vs. Stateless PBAC (`Cerbos`, `Cedar`, `OPA`)

## Summary

By late 2026, authorization architecture splits cleanly between **policy-as-graph (Zanzibar ReBAC)**—led by **`OpenFGA`** (promoted to **CNCF Incubating** on Oct 28, 2025, supporting Postgres, MySQL, and **SQLite**) and **`AuthZed` `SpiceDB`** (Apache-2.0, Postgres/CockroachDB/Spanner, differentiated by **`ZedTokens`** consistency to eliminate the Zanzibar **"New Enemy Problem"**)—and **stateless policy-as-code (PBAC/ABAC)** engines like **`Cerbos`**, **`Cedar`**, and **`OPA`**.

## Architecture & Evolution

- **Why Zanzibar Is a Database (`SpiceDB` & `OpenFGA`)**:
  - Relationship tuples (`user -> relation -> object`) must be written ahead of query time into a backing datastore so the engine can answer recursive graph checks (`CheckPermission`) and reverse lookups (`ListObjects` / `LookupResources`) across nested folders, teams, and derived roles.
- **`SpiceDB` vs. `OpenFGA` (2026 Comparison)**:
  - **`SpiceDB` (`AuthZed`, Apache-2.0)**: Closest to Google's original Zanzibar paper; exposes **`ZedTokens`** so callers can enforce _"read at least as fresh as write X"_ (preventing revoked permissions from staying valid in stale caches—the New Enemy Problem) plus inline schema caveats. Typically self-hosted on PostgreSQL, CockroachDB, or Google Spanner on Kubernetes.
  - **`OpenFGA` (CNCF Incubating, Oct 28, 2025)**: Vendor-neutral CNCF governance (originally Auth0/Okta), multi-store isolation, HTTP + gRPC APIs, Helm charts, OpenTelemetry, and **SQLite** datastore support alongside Postgres/MySQL—making local/dev and lightweight self-hosting dramatically simpler!
- **Stateless PBAC Counterpart (`Cerbos`, `Cedar`, `OPA`)**:
  - Best for attribute-heavy, Git-versioned policy rules (with formal verification in AWS `Cedar`), but lacks native persisted relationship-graph storage or `ListObjects` queries.

## Design Trade-Offs & Failure Modes

- **Multi-Hop Latency Tax**: ReBAC graph traversal adds real hop latency (Oct 2026 benchmarks show ~`5.6 ms` P99 for a base check on a 2-CPU pod, plus ~`2 ms` added when traversing 3 relationship hops)—requiring careful schema depth hygiene and caching.
- **Dual-Write Synchronization**: Applications must keep Zanzibar relationship tuples transactionally in sync with primary domain state (outbox pattern or transactional writes) to prevent ghost permissions.

## Cross-Platform, Wasm & Android Implications

- Exposed via gRPC/HTTP APIs to any Rust/Go/TS/Android client; `OpenFGA`'s SQLite backend also enables zero-dependency local testing in Nix devShells and CI.

## Concrete Relevance to `developing-today/code`

- **`id` & `Launchpad` AuthZ**: Compare **[`SpiceDB` (`ZedTokens`) vs. `OpenFGA` (SQLite/Postgres) for `id` & `Launchpad`](spicedb-zedtokens-vs-openfga-sqlite-for-id-and-launchpad-authz.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenFGA` CNCF Incubating promotion (Oct 28, 2025, Postgres/MySQL/SQLite, HTTP/gRPC, Helm, OTel), `SpiceDB` Apache-2.0 + `ZedTokens` New Enemy Problem mitigation + Postgres/CockroachDB/Spanner datastores, and PBAC vs. ReBAC architectural distinctions are verified from `permit.io` (Oct 29, 2026), `startwithidentity.com` (Nov 5, 2026), and `authzed.com`.
- **Vendor/Third-Party Benchmark**: `5.6 ms` P99 base check + `~2 ms` for 3 hops (`658` checks/s per 2-CPU pod) is from Oct 9, 2026 Permit.io/Nexus testing.

## Primary Citations

- [Permit.io — `OpenFGA` vs. `SpiceDB`, `Cerbos`, `OPA` & `Cedar` (Oct 29, 2026)](https://www.permit.io/blog/openfga-alternatives-fga-comparison)
- [StartWithIdentity — `OpenFGA` vs. `AuthZed` (`SpiceDB`) vs. `Cerbos` (Nov 5, 2026)](https://startwithidentity.com/compare/openfga-vs-authzed-vs-cerbos/)
- [AuthZed Blog — Policy-Based Access Control (PBAC) vs. Google Zanzibar](https://authzed.com/blog/policy-based-access-control)

## Living Roc Host ABI Cross-Reference

Capability-gated `id` worlds and ReBAC-authorized participant surfaces under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `44532836d5e3`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
