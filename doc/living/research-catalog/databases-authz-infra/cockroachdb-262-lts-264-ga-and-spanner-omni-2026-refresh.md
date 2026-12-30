# CockroachDB v26.2 LTS / v26.4 GA and Google Cloud Spanner Omni (2026 Refresh)

- **Slug**: `cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [CockroachDB 25.2/25.4 LTS and 26.1 (2025-2026)](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [Google Cloud Spanner Graph & ISO GQL (2025-2026)](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [YugabyteDB 2025.2 LTS and 2026.1 STS](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md)
  - [TiDB 8.5 LTS, TiKV, TiFlash & TiDB X](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md)
  - [Starter: Spanner Omni Developer vs. CockroachDB 26.4 Self-Hosted Eval for Fleet & Super](./spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super.md)

## Executive Summary

Late 2026 reshaped the distributed SQL landscape along two axes that directly affect **Fleet**, **Super**, and **homelab** architectures:

1. **CockroachDB `v26.2` LTS & `v26.4` GA**: Cockroach Labs promoted `v26.2` (`v26.2.7+`, 2026-09-23) to LTS and shipped `v26.4` GA (2026-10-26, built on Go `1.26.10`). Two operational milestones stand out: **general availability of default hybrid post-quantum TLS 1.3 key exchange** (`X25519MLKEM768`, plus `SecP256r1MLKEM768` and `SecP384r1MLKEM1024`) and **annual `.4`-to-`.4` skip-level upgrades** starting with `v26.4` (allowing clusters to upgrade once per year from `v26.4` directly to `v27.4` without stepping through intermediate `.2` releases).
2. **Google Cloud Spanner Omni (`2026.r4-lts` GA & `2026.r5.2`)**: Historically locked strictly to Google Cloud and hardware TrueTime, Google launched **Spanner Omni** (Preview April 22, 2026; GA `2026.r4-lts` September 30, 2026; `2026.r5.2` November 22, 2026; Helm chart `3.0.0` December 14, 2026) — a self-managed Spanner runtime for VMs, Linux containers, Kubernetes (GKE/EKS/AKS/on-prem), air-gapped environments, and macOS Apple Silicon laptops, backed by Paxos synchronous replication and a **software-defined TrueTime API**.

## Architecture & Evolution

### CockroachDB v26.2 LTS -> v26.4 GA

- **Release cadence & upgrade ergonomics (Verified)**: CockroachDB alternates Regular (later promoted to LTS) and Innovation releases (`v25.4` LTS maintenance until `2027-05-03`; `v26.2` LTS maintenance until `2027-09-23`, assistance until `2028-09-23`; `v26.4` GA initial release `2026-10-26`, maintenance until `2027-10-26`). Starting with `v26.4`, annual `.4` releases support direct skip-level upgrades (`v26.4 -> v27.4 -> v28.4`), though upgrading _to_ `v26.4` still requires `v26.2` or `v26.3` first ([CockroachDB Releases Overview](https://docs.cockroachlabs.com/docs/releases), [What's New in v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4)).
- **Post-Quantum Cryptography (Verified)**: Previewed in `v26.2.0` (`X25519MLKEM768`) and GA in `v26.4`, CockroachDB negotiates NIST FIPS 203 ML-KEM hybrid TLS 1.3 key exchange by default across SQL clients, node-to-node RPCs, DB Console, physical/logical replication streams, and outbound changefeed/KMS/backup connections when the peer supports ML-KEM. Go `1.26` in `v26.4` adds `SecP256r1MLKEM768` and `SecP384r1MLKEM1024` for CNSA 2.0 / FIPS algorithm agility ([Post-Quantum CockroachDB Blog](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)). Note: Self-Hosted Enterprise still defaults to AES-128 at rest unless rotated with `cockroach gen encryption-key --size 256`, and clients lacking ML-KEM silently fall back to classical TLS 1.3.
- **SQL, Schema & Operational Upgrades in `v26.4` (Verified)**:
  - `FOR EACH STATEMENT` triggers with `REFERENCING OLD TABLE AS` / `NEW TABLE AS` transition tables on `INSERT`, `UPDATE`, `DELETE`, and `UPSERT`.
  - `ALTER TABLE ... ALTER COLUMN ... SET DATA TYPE` now supports rewriting on-disk columns that participate in secondary indexes (automatically rebuilding affected indexes; inverted indexes remain unsupported).
  - `ALTER TYPE ... DROP VALUE IF EXISTS`, `DROP TYPE ... CASCADE`, and `ALTER DOMAIN ... VALIDATE CONSTRAINT`.
  - **Secondary-index Row-level TTL**: TTL jobs automatically scan a secondary index on the expiration column when the estimated expired fraction is below `sql.ttl.index_scan.auto_max_expired_fraction` (default `0.05`), avoiding full primary-index scans on large tables.
  - **Encrypted Online Fast Restore**: `WITH EXPERIMENTAL COPY` restores now work from encrypted `v26.4+` backups when encryption at rest is enabled on all target stores.
  - `IMPORT INTO ... WITH execution_locality = '...'` constrains import execution to matching locality nodes, reducing cross-region egress and cloud IAM token failures.
  - `INSPECT TABLE` / `INSPECT DATABASE` consistency checks now support partial indexes.

### Google Cloud Spanner Omni (2026.r4-lts -> 2026.r5.2)

- **Self-Managed Spanner Architecture (Verified)**: Spanner Omni runs Spanner's Paxos-replicated, auto-sharded multi-model engine (GoogleSQL, PostgreSQL dialect, Spanner Graph / ISO GQL, key-value, full-text search, and ANN vector search) outside GCP on Linux (RHEL 9, Ubuntu 22), macOS (M1/M2/M3), VMs, Docker/OCI containers, and Kubernetes (`Helm chart 3.0.0`, separate StatefulSets for root and non-root servers) ([Spanner Omni Overview](https://docs.cloud.google.com/spanner-omni/overview), [Spanner Omni Release Notes](https://docs.cloud.google.com/spanner-omni/release-notes)).
- **Software-Defined TrueTime (Verified; Vendor Claim on Parity)**: Because on-prem and third-party clouds lack Google's GPS + atomic-clock hardware, Spanner Omni uses a software-defined TrueTime API with error-bounded time synchronization (including an init container granting `/dev/vmclock` permissions on AWS). Google claims external consistency parity, though `2026.r1-beta.1` fixed a notable TrueTime bug where time servers entered repeated failover and spiked the uncertainty window — illustrating that software TrueTime introduces operational sensitivity to NTP/PTP/VM clock jitter.
- **Topologies & Hardware Footprint (Verified)**:
  - _Single server_: local dev (macOS 4 GB RAM / 10 GB disk; backup/restore allowed unrestricted at <= 4 vCPUs; upgrades incur downtime).
  - _Single-zone_: minimum 3 servers.
  - _Multi-zone (regional)_: minimum 3 zones, >= 1 server/zone (3 servers/zone recommended; 4 vCPUs / 16 GB RAM per VM/pod; 4 GB RAM per vCPU on-prem; ext4 SSD).
  - _Multi-cluster (multi-regional)_: 3 zones across >= 2 clusters, >= 3 servers/zone.
- **2026.r4-lts & 2026.r5.2 Features (Verified)**: Spanner queues, ANN vector search up to 1B vectors via dedicated stateless compute workers (Commercial edition), username/password over TLS (Java `6.119.0+`, Go `v1.94.0+`, Python `3.72.0+`), and `2026.r5.2` fixes for strong read consistency after splits and buffered DML commits on multiplexed sessions.

## Design Trade-Offs & Failure Modes

| Dimension                     | CockroachDB v26.2 LTS / v26.4 GA                                                 | Google Cloud Spanner Omni (2026.r4-lts / r5.2)                                                        |
| ----------------------------- | -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **Consensus & Time**          | Per-range Raft + Hybrid Logical Clocks (HLC); max clock offset abort             | Per-split Paxos + software-defined TrueTime API (commit-wait on uncertainty)                          |
| **License & Self-Host Model** | Source-available BSL / Enterprise license; single binary, mature K8s operator    | Proprietary binary; free **Developer** edition (non-prod) + paid **Commercial** per-vCPU subscription |
| **Data Models**               | PostgreSQL wire-compatible relational + C-SPANN vector + JSONB                   | Multi-model: GoogleSQL, PostgreSQL dialect, ISO GQL Graph, ANN vectors (Commercial workers), FTS      |
| **Post-Quantum TLS**          | Default GA `X25519MLKEM768` + NIST ML-KEM groups (`v26.4`)                       | Standard TLS/mTLS (no ML-KEM default documented as of Dec 2026)                                       |
| **Operational Maturity**      | Mature self-hosted multi-region, backup/restore, annual `.4` skip-level upgrades | First GA (`2026.r4-lts` Sept 2026); early split-read & TrueTime failover bugs still shaking out       |

- **Failure Modes to Watch**:
  1. _CockroachDB LDR Resurrection & Legacy Proxies_: `v26.4` fixed an LDR (Logical Data Replication) bug where the destination did not hold a Protected Timestamp (PTS), risking resurrection of deleted rows. Additionally, enabling ML-KEM hybrid TLS increases ClientHello handshake size; older L4/L7 proxies or load balancers can drop fragmented ClientHellos unless audited end-to-end.
  2. _Spanner Omni Edition & Clock Traps_: Spanner Omni's Developer edition is strictly non-production and omits commercial features (stateless ANN vector workers, audit logging, enterprise support; note that `2026.r4-lts` enabled TLS/mTLS in Developer edition while the product landing page still lists mTLS/at-rest encryption/backup-restore as excluded from Developer—verify against exact release build before relying on Developer security features). Software TrueTime uncertainty spikes directly stall commit-wait latency under NTP/PTP degradation.

## Benchmarks, Standards & Cross-Platform / Wasm / Android Implications

- **Standards**: NIST FIPS 203 (ML-KEM) / CNSA 2.0 hybrid TLS 1.3 in CockroachDB `v26.4`; ISO/IEC 39075 GQL in Spanner Omni; PostgreSQL wire protocol (`pgwire`) in both (fuller DDL/trigger parity in CockroachDB `v26.4`).
- **Benchmarks**: No independent third-party TPC-C or YCSB head-to-head exists yet for Spanner Omni `2026.r4-lts` vs. CockroachDB `v26.4` on identical bare-metal hardware; Cockroach Labs' comparison page explicitly characterizes Spanner Omni as newer and operationally less flexible (vendor claim, [CockroachDB vs. Spanner](https://www.cockroachlabs.com/compare/cockroachdb-vs-google-spanner/)).
- **Cross-Platform / Wasm / Android**: Neither engine embeds in Wasm or Android; both are server-side distributed stores accessed over gRPC (Spanner) or `pgwire`/TLS (CockroachDB). For local dev on macOS Apple Silicon (Drew's MacBook), both run natively (`cockroach start-single-node` vs. Spanner Omni single-server macOS package).

## Relevance to `developing-today/code` (Fleet, Super, Atlas, Homelab)

- **Super & Fleet**: CockroachDB `v26.4` remains the stronger self-hosted choice for multi-region transactional state when PostgreSQL compatibility, annual skip-level upgrades, and default post-quantum TLS matter. Spanner Omni Developer edition is worth evaluating strictly as a local/staging parity target if **Atlas** or **Fleet** adopts managed Google Cloud Spanner Graph + relational storage in GCP (leveraging Drew's GCP footprint without needing the limited Spanner Emulator).
- **Homelab / Talos**: Spanner Omni's 4 GB RAM/vCPU and 3-server minimum per zone (9 servers recommended for multi-zone) plus proprietary per-vCPU production licensing make it impractical for production homelab clusters compared to CloudNativePG or CockroachDB; reserve Spanner Omni for local macOS prototyping or GCP-hybrid staging.

## Primary Citations

1. [Cockroach Labs Releases Overview](https://docs.cockroachlabs.com/docs/releases) — `v25.4` LTS, `v26.2` LTS, `v26.4` GA support windows and annual `.4` upgrade policy.
2. [What's New in CockroachDB v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4) — Go `1.26.10`, statement-level triggers, secondary-index TTL, encrypted fast restore, `execution_locality`, LDR PTS fix.
3. [Start Your Database's Post-Quantum Transition with CockroachDB 26.4](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/) — Default `X25519MLKEM768` GA, NIST curve ML-KEM groups, AES-256 rotation guidance.
4. [Spanner Omni Release Notes](https://docs.cloud.google.com/spanner-omni/release-notes) — `2026.r4-lts` GA, `2026.r5.2`, Helm chart `3.0.0`, TrueTime failover fix, ANN vector workers.
5. [Spanner Omni Overview](https://docs.cloud.google.com/spanner-omni/overview) — Deployment topologies, software-defined TrueTime, hardware requirements, client endpoints.
6. [Spanner Omni Editions Overview](https://docs.cloud.google.com/spanner-omni/editions-overview) — Developer (free non-prod) vs. Commercial (90-day PoC / annual per-vCPU subscription).
7. [Spanner Omni Product Page](https://cloud.google.com/products/spanner/omni) — Multi-model positioning and Developer edition exclusions.
