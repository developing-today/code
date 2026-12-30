# Research Library Status — Lane 4 Batch 014 (`databases-authz-infra`)

- **Series ID**: `research-library-lane4-b014-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785
- **Base Commit**: `d183ef1180735e9550405d2681e3719f6f825dfb`

## Batch 014 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/duckdb-duckpgq-iceberg-r2-edge-analytics.md` — DuckDB + DuckPGQ (ISO SQL:2023 SQL/PGQ, DuckDB v2.0 `GrammarExtension` activation, graph algorithms & factorized joins) paired with Cloudflare Basin Catalog (GA Apache Iceberg REST catalog on R2).
2. `doc/living/research-catalog/software-tools/cilium-tetragon-ebpf-kubernetes-runtime-security.md` — Cilium Tetragon eBPF `TracingPolicy` enforcement on immutable Talos Linux (1.14.1 / Tetragon 1.7.1) and five critical hardening pitfalls (`exportDenyList`, Unix-socket gRPC, `/sys/kernel/tracing`, `redactionFilters`, off-node log shipping).
3. `doc/living/research-catalog/software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md` — Litestream v0.5.x tiered LTX replication (`L0`→`L1`/`L2`→`L9`) on Cloudflare R2, Issue #976 / PR #981 L0 deletion fix on Talos/K8s, and Litestream VFS read replicas (Go 1.26+/CGO, 512–65536B page auto-detection).

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/protocols-standards/apache-iceberg-rest-catalog-r2-interop.md` — Apache Iceberg REST Catalog protocol, credential vending, and Cloudflare Basin Catalog multi-engine interop.
5. `doc/living/research-catalog/software-tools/openbao-vault-kubernetes-talos-secrets.md` — OpenBao (MPL-2.0 Vault fork) auto-unseal, Raft storage, and CLI/env-free secret injection on Talos Linux.
6. `doc/living/research-catalog/protocols-standards/ltx-sqlite-immutable-transaction-log-format.md` — LTX binary format specification, CRC-64 checksums, tiered compaction, and VFS page indexing.

### Tracker

7. `doc/living/research-catalog/STATUS-lane4-b014.md` — This batch status tracker.

## Next Queue Candidates (Lane 4 Batch 015+)

- Promote `apache-iceberg-rest-catalog-r2-interop.md`, `openbao-vault-kubernetes-talos-secrets.md`, and `ltx-sqlite-immutable-transaction-log-format.md` from `r1` → `r2`.
- Evaluate XCP-ng + Xen Orchestra CSI / LINSTOR storage integration and PostgreSQL 18 async I/O + Citus / pg_duckdb distributed analytics.
