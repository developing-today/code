---
slug: cockroachdb-v26-4-spicedb-datastore-hardening
title: "Hardening CockroachDB v26.4 (FIPS 140-3, RLS View Check & Auto-Indexed TTL) as a SpiceDB Datastore"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-06-27"
related_items:
  - cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md
---

# Hardening `CockroachDB v26.4` (`FIPS 140-3`, RLS View Check & Auto-Indexed TTL) as a `SpiceDB` Datastore

- **Status**: `r2` (promoted primary-source hardening profile)
- **Lane**: Lane 4 — Databases, AuthZ & Infra
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [`CockroachDB v26.1`–`v26.4` Findings](cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md)

## 1. Executive Summary

Running **CockroachDB `v26.4`** (latest patch `v26.4.3`, released December 16, 2026) as the distributed datastore behind **SpiceDB** and **`Super`** provides serializable multi-node consensus, annual `.4`-to-`.4` skip-level upgrades, and GA hybrid post-quantum TLS 1.3 (`X25519MLKEM768`, `SecP256r1MLKEM768`, `SecP384r1MLKEM1024`) built on **Go `1.26.10`**—notably superseding the earlier `r1` starter assumption of Go `1.25` ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4), [CockroachDB Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)).

This hardening guide defines the exact `v26.4` cluster baseline for `SpiceDB` and `Super`: enforcing strict FIPS 140-3 (`GODEBUG=fips140=only`), upgrading self-hosted encryption at rest from the default AES-128 to **AES-256**, pinning `sql.auth.skip_underlying_view_privilege_checks.enabled = false`, tuning auto-indexed Row-Level TTL (`sql.ttl.index_scan.auto_max_expired_fraction`), and validating encrypted fast online restores (`WITH EXPERIMENTAL COPY`) before production cutover.

## 2. Architecture, History & Evolution (`v26.2` → `v26.4.3`)

- **Annual skip-level upgrade cadence**: Starting with `v26.4`, clusters can upgrade directly between annual `.4` releases (`v26.4` → `v27.4` → `v28.4`) without intermediate hops; reaching `v26.4` initially requires running `v26.2` or `v26.3` ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4), [CockroachDB `26.4` Launch Blog](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)).
- **Go `1.26.10` & GA Hybrid Post-Quantum TLS 1.3**: `v26.4` upgrades the Go toolchain from `1.25` to `1.26.10` (unaffected by the eMudhra CA compromise), promotes hybrid post-quantum TLS 1.3 key exchange to GA across client-to-node and node-to-node links, retains `X25519MLKEM768` as default, and adds `SecP256r1MLKEM768` and `SecP384r1MLKEM1024` for NIST-curve environments ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4), [CockroachDB Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)).
- **Strict FIPS 140-3 mode**: Strict FIPS mode (`GODEBUG=fips140=only`) requires `v26.4` FIPS-ready builds. Under FIPS mode, clients must offer P-256, P-384, or a FIPS-approved hybrid group; clients offering **only** `X25519` are refused ([CockroachDB Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)).
- **Persisted contention & SQL CPU observability**: `v26.4` persists statement/transaction execution insights across node restarts, adds `information_schema.crdb_contention_activity` (attributing both waiting and blocking SQL statements on lock/latch contention), and measures SQL CPU time on 100% of executions instead of sampling ([CockroachDB `26.4` Launch Blog](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)).

## 3. Hardened Cluster Settings & Operational Baseline

### 3.1 Security & Privilege Settings Baseline

| Control / Setting                                        | Hardened Value                                      | Rationale & Verification                                                                                                                                                                                                                                                    |
| -------------------------------------------------------- | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sql.auth.skip_underlying_view_privilege_checks.enabled` | `false`                                             | Enforces privilege checks on underlying tables referenced by views, closing view-bypass privilege escalation ([Cluster Settings](https://docs.cockroachlabs.com/docs/stable/cluster-settings), [What's New in `v25.2`](https://docs.cockroachlabs.com/docs/releases/v25.2)) |
| **FIPS 140-3 Runtime**                                   | `GODEBUG=fips140=only` on `v26.4` FIPS-ready build  | Enforces FIPS-validated crypto; verify SpiceDB Go/pgx driver negotiates P-256/P-384/ML-KEM hybrid rather than X25519-only ([Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/))                                                               |
| **Encryption at Rest**                                   | AES-256 (`cockroach gen encryption-key --size 256`) | Self-hosted Enterprise defaults to AES-128; rotate explicitly to AES-256 so new writes encrypt immediately and background rewrites re-encrypt existing SSTables ([Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/))                         |
| **TLS Certificates**                                     | RSA `>= 3072`-bit or ECDSA `P-384` with short TTLs  | Aligns CA, node, and client certificates with CNSA 2.0 / post-quantum transition guidance ([Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/))                                                                                               |
| **Preview / Experimental Flags**                         | Disabled in prod except scoped DR drills            | Cockroach Labs marks experimental builds/features ineligible for production SLA commitments ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4))                                                                                                   |

### 3.2 Auto-Indexed Row-Level TTL for Ephemeral Tokens & Sessions

In `v26.4`, Row-Level TTL automatically discovers and scans a secondary index on the expiration column instead of performing full primary-index table scans—dramatically cutting read/write amplification on large tables (such as `Super` session tables or short-lived capability/audit tables) where only a small slice of rows is expired ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4)):

- **Threshold knob**: Controlled by `sql.ttl.index_scan.auto_max_expired_fraction` (default `0.05`, i.e., `5%`). When the estimated expired fraction is below the threshold, TTL uses the expiration secondary index; setting `0` disables index-scan TTL and `1` forces index-scan whenever a usable index exists.
- **SpiceDB caveat**: Do **not** attach custom CockroachDB Row-Level TTL directly onto SpiceDB's internal `relation_tuple` tables—SpiceDB manages its own MVCC revision history and garbage collection (`--datastore-gc-window`) to keep `ZedToken` snapshots valid. Use auto-indexed TTL strictly on application-owned tables (`Super` ephemeral tokens, webhook delivery logs, idempotency keys).

### 3.3 Encrypted Fast Online Restore Drills (`WITH EXPERIMENTAL COPY`)

`v26.4` adds support for restoring from **encrypted backups** using online fast restores (`WITH EXPERIMENTAL COPY`), provided two prerequisites hold ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4)):

1. The backup was taken on a **`v26.4` or later** cluster.
2. **Encryption at rest is enabled on all stores** in the restoring cluster.

Run quarterly restore drills into an isolated namespace/cluster verifying: (a) KMS key wrapping succeeds, (b) `INSPECT DATABASE` (which now validates partial indexes cleanly in `v26.4`) reports zero anomalies, and (c) SpiceDB boots against the restored datastore and passes `zed validate` / smoke `CheckPermission` probes.

## 4. Trade-Offs, Failure Modes & Performance Considerations

- **SpiceDB connection-pool starvation**: AuthZed recommends monitoring `pgxpool_empty_acquire` when running SpiceDB on CockroachDB/Postgres so pods do not stall waiting for DB connections under bursty `CheckPermission` traffic ([SpiceDB Best Practices](https://authzed.com/docs/spicedb/best-practices)).
- **Contention attribution on hot tuples**: When many writers update the same SpiceDB namespace/object or `Super` counter concurrently, query `information_schema.crdb_contention_activity` in `v26.4` to pinpoint exact blocking statements without waiting for transient in-memory debug pages to expire ([CockroachDB `26.4` Launch Blog](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)).
- **Middlebox / load-balancer TLS handshake failure**: Hybrid ML-KEM TLS 1.3 ClientHellos are larger than classical handshakes; older L4/L7 proxies or firewalls can truncate or drop them. Inventory every hop (`openssl s_client -starttls postgres -connect <host>:26257`) and confirm `Negotiated TLS1.3 group: X25519MLKEM768` (or `SecP256r1MLKEM768` under strict FIPS) ([Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)).
- **Cross-platform / Wasm / Android implications**:
  - **Browser / Wasm (`id`, `Super`) & Android**: Clients never connect directly to CockroachDB; they talk to API gateways over HTTPS/WebTransport, while SpiceDB and backend services hold pooled, FIPS-compliant TLS 1.3 connections to CockroachDB inside the private `Fleet`/Talos network.

## 5. Evidence Classification

- **Verified Facts**:
  - CockroachDB `v26.4` (latest `v26.4.3`, Dec 16, 2026) is built with Go `1.26.10`, introduces annual `.4` skip-level upgrades, supports encrypted backups with online fast (`WITH EXPERIMENTAL COPY`) restores when backed up on `26.4+` with encryption at rest on all stores, adds automatic secondary-index scans for Row-Level TTL (`sql.ttl.index_scan.auto_max_expired_fraction`, default `0.05`), and adds partial-index consistency checks in `INSPECT TABLE`/`INSPECT DATABASE` ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4)).
  - Hybrid post-quantum TLS 1.3 is GA in `v26.4` (`X25519MLKEM768` default plus `SecP256r1MLKEM768` and `SecP384r1MLKEM1024`); strict FIPS mode (`GODEBUG=fips140=only`) requires `v26.4` FIPS-ready builds and rejects X25519-only clients; self-hosted Enterprise defaults to AES-128 at rest unless rotated with `cockroach gen encryption-key --size 256` ([CockroachDB Post-Quantum Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)).
  - Setting `sql.auth.skip_underlying_view_privilege_checks.enabled = false` enforces privilege checks on underlying tables ([Cluster Settings](https://docs.cockroachlabs.com/docs/stable/cluster-settings), [What's New in `v25.2`](https://docs.cockroachlabs.com/docs/releases/v25.2)).
  - `v26.4` adds persisted `information_schema.crdb_contention_activity` and 100% SQL CPU time measurement ([CockroachDB `26.4` Launch Blog](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)).
- **Vendor / Upstream Claims**:
  - Cockroach Labs highlights that auto-indexed TTL reduces TTL job cost on large tables with small expired fractions and that persisted execution insights survive node restarts ([What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4), [CockroachDB `26.4` Launch Blog](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)).
- **Speculation / Open Engineering Questions**:
  - Exact p99 `CheckPermission` latency difference between single-region CockroachDB `v26.4` (strict FIPS + AES-256) and single-node Postgres 18 on the homelab Threadripper cluster has not yet been benchmarked.
  - Note on `v26.4` upgrade stats: upgrading clears persisted statement/transaction statistics before collection resumes automatically, so pre-upgrade baselines should be exported beforehand.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & Homelab**: Establishes the hardened CockroachDB `v26.4` datastore profile (AES-256 at rest, Go `1.26.10` FIPS 140-3, view-privilege enforcement, and quarterly encrypted `WITH EXPERIMENTAL COPY` restore drills) for `SpiceDB` and multi-node stateful workloads.
- **`Super` & `id`**: Uses auto-indexed Row-Level TTL (`sql.ttl.index_scan.auto_max_expired_fraction`) for expiring sessions, invite tokens, and webhook logs without full-table scan spikes, while keeping `SpiceDB` tuple GC independent.
- **`Launchpad`**: Benefits from `v26.4` persisted `crdb_contention_activity` diagnostics when debugging bursty deployment/permission writes.
- **`Roc`**: Backend services calling into `SpiceDB` / `Super` remain decoupled from DB cryptographic settings because TLS 1.3 ML-KEM/FIPS negotiation is handled at the Rust/Go datastore driver boundary.

## 7. Primary Citations & Cross-Links

- [CockroachDB Docs — What's New in `v26.4`](https://docs.cockroachlabs.com/docs/releases/v26.4)
- [CockroachDB Blog — Post-Quantum Transition & FIPS 140-3 in `26.4`](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)
- [CockroachDB Blog — `26.4` Overview (Skip-Level Upgrades, Contention Views, Online Restore)](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)
- [CockroachDB Docs — Cluster Settings (`sql.auth.skip_underlying_view_privilege_checks.enabled`)](https://docs.cockroachlabs.com/docs/stable/cluster-settings)
- [CockroachDB Docs — What's New in `v25.2` (Underlying View Privilege Checks)](https://docs.cockroachlabs.com/docs/releases/v25.2)
- [SpiceDB Best Practices — AuthZed Docs](https://authzed.com/docs/spicedb/best-practices)
- Related catalog entry: [`CockroachDB v26.1`–`v26.4` Findings](cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md)
