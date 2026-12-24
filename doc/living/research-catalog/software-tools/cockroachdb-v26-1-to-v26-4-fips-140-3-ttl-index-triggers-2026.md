---
slug: cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026
title: "CockroachDB v26.1–v26.4 (2026): Native Go 1.25 FIPS 140-3, Statement-Level Triggers, Auto-Indexed TTL & Fast Encrypted Restores"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - cockroachdb-v26-4-spicedb-datastore-hardening.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `CockroachDB v26.1`–`v26.4` (2026): Native Go `1.25` FIPS 140-3, Statement-Level Triggers, Auto-Indexed TTL & Fast Encrypted Restores

## Summary

Across **`v26.1`** through **`v26.4.3`** (released **December 16, 2026**; alongside `v25.4` LTS supported through May 2027), **CockroachDB** closed major PostgreSQL-compatibility and operational gaps—introducing **Go 1.25 native FIPS 140-3** (dropping OpenSSL), **statement-level triggers with transition tables**, **automatic secondary-index scans for Row-Level TTL**, **locality-scoped `IMPORT INTO`**, and **online fast restores from encrypted backups**.

## Architecture & Evolution

- **`v26.1` Security & Crypto Modernization (Jul 2026)**:
  - Replaced OpenSSL with **Go `1.25`'s native FIPS 140-3** cryptographic module for simpler, kernel-independent deployments ahead of FIPS 140-2's September 2026 Historical transition.
  - Fixed a critical **view-owner privilege & RLS check bug** where selecting from a view kept working after the owner lost underlying table privileges (enforced by setting `sql.auth.skip_underlying_view_privilege_checks.enabled = false`).
- **`v26.4.0`–`v26.4.3` SQL & Operations (`Oct–Dec 2026`)**:
  - **PostgreSQL Parity**: Added `FOR EACH STATEMENT` triggers with `REFERENCING OLD/NEW TABLE` transition tables, `DROP TYPE ... CASCADE`, `ALTER DOMAIN ... VALIDATE CONSTRAINT`, and `ALTER COLUMN ... SET DATA TYPE` rewriting columns inside secondary indexes (inverted indexes still excluded).
  - **Auto-Indexed Row-Level TTL**: TTL jobs now automatically scan a secondary index on the expiration column whenever the estimated expired fraction is below `sql.ttl.index_scan.auto_max_expired_fraction` (default `0.05`), slashing full-table scan cost on massive tables.
  - **Encrypted Fast Restores & Locality Imports**: `WITH EXPERIMENTAL COPY` online fast restores now support encrypted backups (requires `26.4+` backup + encryption-at-rest on all restoring stores), and `IMPORT INTO ... WITH execution_locality` pins import workers to a target region to cut cross-region egress.

## Design Trade-Offs & Failure Modes

- **Backward-Compatible Security Default Trap**: `sql.auth.skip_underlying_view_privilege_checks.enabled` defaults to **`true`** so upgrades don't break legacy views—security-sensitive clusters must explicitly flip it to **`false`**.
- **Preview Feature Risk**: `v26.1` release notes highlight a rare write-loss bug under `SAVEPOINT` error recovery when opt-in **buffered writes** were enabled (introduced in `v25.2`), underscoring why preview flags should stay off in production.

## Cross-Platform, Wasm & Android Implications

- Distributed server-side SQL cluster (`amd64`/`arm64` Linux/K8s); clients connect over standard PostgreSQL wire protocol (`pgx`, `sqlx`).

## Concrete Relevance to `developing-today/code`

- **`SpiceDB` & `super` Production Datastore**: Apply **[`CockroachDB v26.4` hardening (`FIPS 140-3`, RLS view-check flag, auto-indexed TTL)](cockroachdb-v26-4-spicedb-datastore-hardening.md)** when running distributed multi-region PostgreSQL/ReBAC workloads.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `v26.4.0` (Oct 26, 2026), `v26.4.3` (Dec 16, 2026), `v25.4` LTS support window (May 2027), Go `1.25` native FIPS 140-3 replacing OpenSSL, `sql.auth.skip_underlying_view_privilege_checks.enabled` default `true`, `FOR EACH STATEMENT` triggers + `REFERENCING`, `sql.ttl.index_scan.auto_max_expired_fraction` (`0.05`), encrypted `WITH EXPERIMENTAL COPY` fast restores, `IMPORT INTO ... WITH execution_locality`, and the `v25.2` buffered-writes `SAVEPOINT` fix are verified from `docs.cockroachlabs.com`.

## Primary Citations

- [CockroachDB Docs — What's New in `v26.4` (`v26.4.3`, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.4)
- [CockroachDB Docs — What's New in `v26.1` (Go `1.25` FIPS 140-3 & View Privilege/RLS Fix)](https://docs.cockroachlabs.com/docs/releases/v26.1)
- [CockroachDB Docs — Supported Releases Overview (`v25.4` LTS & `v26.x`, Dec 14, 2026)](https://docs.cockroachlabs.com/docs/releases)
