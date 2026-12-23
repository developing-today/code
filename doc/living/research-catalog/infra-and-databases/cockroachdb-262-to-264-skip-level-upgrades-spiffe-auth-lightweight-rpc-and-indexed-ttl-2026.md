---
slug: cockroachdb-262-to-264-skip-level-upgrades-spiffe-auth-lightweight-rpc-and-indexed-ttl-2026
title: "CockroachDB 26.2–26.4 (Nov–Dec 2026): Skip-Level Upgrades, SPIFFE Workload Identity, Custom Non-gRPC Node RPC & Indexed Row-Level TTL"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - cockroachdb-264-spiffe-identity-vs-spanner-for-fleet.md
---

# `CockroachDB 26.2`–`26.4` (Nov–Dec 2026): Skip-Level Upgrades, SPIFFE Workload Identity, Custom Non-gRPC Node RPC & Indexed Row-Level TTL

## Summary

**`CockroachDB 26.4`** (released November 3, 2026, following `v26.2` LTS) overhauls day-2 distributed SQL operations with **annual skip-level upgrades** (GA), **SPIFFE/X.509 SAN workload identity** mapped directly to SQL users (ideal for autonomous agents and services), **passwordless OIDC+PKCE CLI login**, a startup flag to **disable `root` login**, persisted cluster-wide lock/latch contention views (`information_schema.crdb_contention_activity`), an opt-in **custom lightweight RPC framework** replacing gRPC between nodes (`--use-new-rpc`, Preview), and **indexed row-level TTL** that eliminates full-table expiry scans.

## Architecture & Evolution

- **Identity & Agent Governance (`26.4` GA)**:
  - **SPIFFE Workload Identity**: Enabling `security.client_cert.san_required.enabled` maps X.509 Subject Alternative Names (e.g., SPIRE-issued SPIFFE IDs) directly to SQL users, eliminating shared database passwords.
  - **Disable `root` Login + Table Audit Logging**: A startup flag disables `root` completely, while table-level audit logging tracks every human, service, or AI agent query.
  - **`v26.2` View Privilege Hardening**: `v26.2` fixed view privilege checks so underlying table privileges and view-owner RLS policies are enforced by default, adding PostgreSQL-compatible `security_invoker = true`.
- **Performance & Operational Internals (`26.4`)**:
  - **Lightweight Non-gRPC Inter-Node RPC (Preview)**: Opt-in `--use-new-rpc` replaces gRPC for node-to-node traffic to cut cluster CPU overhead.
  - **Indexed Row-Level TTL**: Finds expired rows via an index on the expiration column so TTL work scales with _expired rows_ rather than total table size.
  - **Locality-Pinned `IMPORT INTO`**: Defaults `REGIONAL BY TABLE` imports to the table's home region, reducing cross-region egress and out-of-region failures.
  - **Persisted Observability**: Statement/transaction insights and `crdb_contention_activity` survive node restarts, with 100% SQL CPU time measurement (eliminating sampling blind spots).

## Design Trade-Offs & Failure Modes

- **LTS Maintenance Patches (Dec 16, 2026)**: `v25.2.32`, `v25.4.24`, and `v26.2.15` patched serious multi-column-family `READ COMMITTED`/`REPEATABLE READ` primary/secondary index corruption bugs, `CVE-2026-39821` (Go IDNA HTTP/2 coalescing), and physical cluster replication failback inconsistency—underscoring the need to stay current on LTS point releases.
- **Upgrade Path Constraint**: Skip-level upgrades take effect _starting from_ `26.4`; clusters must still step through `26.2` to reach `26.4`.

## Cross-Platform, Wasm & Android Implications

- Pure Go server binary runs on Linux `amd64`/`arm64` (including NixOS and Talos Kubernetes clusters); SPIFFE mTLS + PostgreSQL wire compatibility works cleanly from Rust (`tokio-postgres`/`sqlx`) and Cloudflare Workers (`Hyperdrive`).

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `Super` Control Plane**: Compare **[`CockroachDB 26.4` SPIFFE workload identity vs. Google Spanner for `Fleet`](cockroachdb-264-spiffe-identity-vs-spanner-for-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `CockroachDB 26.4` (Nov 3, 2026) features (skip-level upgrades, OIDC PKCE, SPIFFE X.509 SAN mapping, root login disable, `crdb_contention_activity`, `--use-new-rpc` Preview, indexed row-level TTL), `v26.2.15` (`security_invoker` views, canary stats), and Dec 16, 2026 LTS fixes (`v25.2.32`, `v25.4.24`, `CVE-2026-39821`, multi-column-family index corruption) are verified from `cockroachlabs.com/blog/cockroachdb-26-4/` and `docs.cockroachlabs.com/docs/releases/`.

## Primary Citations

- [Cockroach Labs — `CockroachDB 26.4` Release Blog (Nov 3, 2026)](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)
- [CockroachDB Docs — What's New in `v26.2` (`v26.2.15` LTS, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.2)
- [CockroachDB Docs — What's New in `v25.4` (`v25.4.24` LTS, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v25.4)
- [CockroachDB Docs — What's New in `v25.2` (`v25.2.32` LTS, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v25.2)
