# `rqlite` `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for Fleet & Homelab Control State (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

Paired with [`rqlite` (`v9.0`–`v10.10.2`)](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md), this starter evaluates `rqlite` against **Turso (Rust SQLite/MVCC + Sync)** and **`etcd`** for small-to-medium replicated control-plane state (node inventory, feature flags, job leases, or audit queues) in `fleet` and homelab services.

## Key Questions for `r2` Promotion

1. **Consistency & Watch Semantics**: Compare `rqlite` `v10.10.2` linearizable reads + HTTP CDC streaming against `etcd` MVCC watch streams and Turso embedded local-first sync.
2. **Failure & Recovery Drills**: Test 3-node Raft quorum loss, S3/R2 auto-restore (`v10.2.4+`), and `v10.0` non-blocking snapshot streaming under slow followers on NixOS/Talos.
3. **Security Posture**: Document mandatory `v10.8.1+` baseline (`-http-pprof` off, Raft-port mTLS + peer CN verification, `ATTACH`/`VACUUM INTO` blocked, dedicated CDC RBAC user).
4. **Rust Client Ergonomics**: Assess Rust HTTP client latency, parameterized batch transactions, and `error_v2` numeric SQLite error handling.

## Cross-Links

- **Parent `r2` Deep Dive**: [`rqlite` (`v9.0`–`v10.10.2`, 2025–2026)](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
- **Related Lane 4 Note**: [Turso Database (formerly Limbo): Rust SQLite Rewrite, io_uring, MVCC & Sync (2025–2026)](../infra-and-databases/turso-database-formerly-limbo-rust-sqlite-rewrite-2025-2026-io-uring-mvcc-begin-concurrent-tantivy-fts-dbsp-and-sync-2026.md)
