# `etcd` v3.6.0 to v3.7.5 (2025–Dec 2026): `RangeStream` (Kubernetes v1.37 KEP-5966), `v3store` Bootstrap, `bbolt` v1.5.1, Dec 2026 Security & Corruption Fixes, and Talos Port-2383 Hardening

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch**: `research-library-lane4-b091-v1`
- **Date**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Announcing etcd v3.6.0 (`etcd.io/blog/2025/announcing-etcd-3.6/`)](https://etcd.io/blog/2025/announcing-etcd-3.6/) (May 15, 2025)
  - [Announcing etcd v3.7.0 (`kubernetes.io/blog/2026/07/08/announcing-etcd-3.7/`)](https://kubernetes.io/blog/2026/07/08/announcing-etcd-3.7/) (July 8, 2026)
  - [Kubernetes v1.37: etcd RangeStream Cuts Memory Use on Large List Reads (`kubernetes.io/blog/2026/09/01/kubernetes-v1-37-etcd-range-stream/`)](https://kubernetes.io/blog/2026/09/01/kubernetes-v1-37-etcd-range-stream/) (September 1, 2026)
  - [etcd Patch Releases: v3.7.1, v3.6.14, and v3.5.33 (`etcd.io/blog/2026/july-23-patch-release/`)](https://etcd.io/blog/2026/july-23-patch-release/) (July 23, 2026)
  - [etcd Patch Releases: v3.7.2, v3.6.15, and v3.5.34 (`etcd.io/blog/2026/sep-21-patch-release/`)](https://etcd.io/blog/2026/sep-21-patch-release/) (September 22, 2026)
  - [etcd Patch Releases: v3.7.3, v3.6.16, v3.5.35 (`etcd.io/blog/2026/oct-22-patch-release/`)](https://etcd.io/blog/2026/oct-22-patch-release/) (October 22, 2026)
  - [etcd Patch Releases: v3.7.4, v3.6.17, v3.5.36 (`etcd.io/blog/2026/nov-17-patch-release/`)](https://etcd.io/blog/2026/nov-17-patch-release/) (November 17, 2026)
  - [etcd Patch Releases: v3.7.5, v3.6.18, v3.5.37 (`etcd.io/blog/2026/dec-15-patch-release/`)](https://etcd.io/blog/2026/dec-15-patch-release/) (December 15, 2026)
  - [Talos Linux v1.14.0-rc.2 Release Discussion (`github.com/siderolabs/talos/discussions/14126`)](https://github.com/siderolabs/talos/discussions/14126)

## 1. Executive Summary

Between May 2025 (`v3.6.0`) and December 15, 2026 (`v3.7.5`), SIG-etcd (now an official Kubernetes SIG) shipped the most consequential architectural modernization of `etcd` since `v3.5.0` (2021):

1. **50%+ Memory Reduction & `RangeStream` (KEP-5966)**: `v3.6.0` cut average memory consumption by at least 50% (reducing default `--snapshot-count` from `100,000` to `10,000` and compacting Raft history more frequently) while raising read/write throughput by ~10% on average. `v3.7.0` added the streaming **`RangeStream` RPC**, which pairs with Kubernetes v1.37's beta-on-by-default `EtcdRangeStream` gate to stream large `LIST` / watch-cache initialization reads in byte-bounded adaptive chunks instead of buffering full pages in both `etcd` and `kube-apiserver`.
2. **End of the `v2store` Era & Official Downgrades**: `v3.6.0` removed `--enable-v2`, made `v3store` the sole source of truth for membership data, introduced Kubernetes-style feature gates, and became the first release to support official cluster downgrades (`etcdctl downgrade validate` / `enable`). `v3.7.0` completed booting directly from `v3store` (`#20187`), deleted `v2discovery`, `apply_v2.go`, and `client/internal/v2`, and completed the `google.golang.org/protobuf` migration (removing deprecated `gogo/protobuf` and `golang/protobuf`).
3. **`bbolt v1.5.1` & `raft v3.7.0` Upgrades**: `v3.7` ships standalone `raft v3.7.0` (hardened `ReadIndex` heartbeat context IDs + partial-snapshot bootstrap) and `bbolt v1.5.1` (enforced database file size limits, `NoStatistics` lock-contention toggle, and critical Dec 15, 2026 nested-bucket free-page corruption fixes).
4. **High-Impact 2026 Security & Correctness Patch Cadence (`v3.7.1`–`v3.7.5`)**: Operators on `v3.5`/`v3.6`/`v3.7` must track the July–December 2026 security and reliability wave—including RBAC watch-boundary and transaction/range bypasses, unbounded TLS accept-loop goroutines (control-plane DoS), `--force-new-cluster` WAL index recovery bugs, missing `rafthttp` stream deadlines, and `bbolt` nested-bucket free-page corruption fixed in **`v3.7.5` / `v3.6.18` / `v3.5.37`**.
5. **Talos Linux v1.14+ / v1.15 Control-Plane Hardening**: Talos v1.14+ defaults to `etcd v3.7.0+` and splits HTTP-only endpoints (`/metrics`, `/health`, gRPC-gateway JSON) onto a dedicated listener on **port `2383`**, keeping client port **`2379`** pure gRPC to avoid Go `net/http` HTTP/2 watch-stream starvation under TLS.

## 2. Release Evolution Matrix (`v3.5` -> `v3.6` -> `v3.7.5`)

| Dimension                           | `etcd v3.5.x` (Latest `v3.5.37`)                                             | `etcd v3.6.x` (May 2025; Latest `v3.6.18`)                                                                               | `etcd v3.7.x` (July 2026; Latest `v3.7.5`)                                                                                                                |
| ----------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Storage & Raft**             | `bbolt v1.3.x` (`v1.3.13`), in-tree `raft`                                   | `bbolt v1.4.x` (`v1.4.4`), standalone `raft v3.6.0`                                                                      | `bbolt v1.5.1` (size limits, `NoStatistics`), standalone `raft v3.7.0`                                                                                    |
| **v2store / v3store**               | `--enable-v2` deprecated; `etcdutl check v2store` added in `v3.5.18+`        | `--enable-v2` removed; `v3store` sole membership source of truth                                                         | Boots directly from `v3store`; `v2discovery`, `apply_v2.go`, `client/internal/v2` deleted (v2 snapshots retained until `v3.8`)                            |
| **Large Reads & Indexes**           | Unary `Range` buffers full response                                          | Unary `Range` (~10% higher avg throughput, >=50% lower avg memory)                                                       | **`RangeStream` RPC** (byte-bounded adaptive chunks; K8s v1.37 `EtcdRangeStream`), index-only `keys_only` Range (`#21791`), faster interval-tree `find()` |
| **Leases & Transport**              | Standard lease renewal & TCP                                                 | `/livez` & `/readyz`, `v3discovery`, feature gates, downgrade support                                                    | **`FastLeaseKeepAlive`** (skips applied-index wait), prioritized `LeaseRevoke` under overload, Unix socket endpoints (single-member)                      |
| **Protobuf & Toolchain**            | `gogo/protobuf`                                                              | `grpc-gateway@v2` (with v1/v2 shim), Linux/ARM64 Tier 1                                                                  | Full `google.golang.org/protobuf` migration, `grpc-middleware v2`, multiarch-only container images, Go `1.26.12` (`v3.7.5`)                               |
| **Breaking CLI / Endpoint Changes** | Peer port accidentally served client traffic; `etcdctl` overlapped `etcdutl` | Peer port rejects client traffic (`#13565`); offline `defrag`/`snapshot status`/`restore` moved exclusively to `etcdutl` | All `--experimental-*` flags removed; `grpc.WithBlock` ignored; `etcdutl` adds timeout flag to all commands                                               |

## 3. Architecture & Performance Deep Dive

### 3.1 `RangeStream` & Kubernetes v1.37 Watch-Cache Initialization (KEP-5966)

Prior to `etcd v3.7`, `kube-apiserver` paginated watch-cache initialization and cache-bypass `LIST` queries by **key count**. Because key-count pagination is blind to object byte size, a single page of large objects (such as Pods with heavy status/annotations or large CRDs) could spike memory simultaneously in `etcd` (assembling the full unary `Range` buffer) and `kube-apiserver` (holding the full response during decode), risking control-plane OOM kills.

- **Adaptive Byte-Bounded Streaming**: `RangeStream` accepts the same `RangeRequest` as `Range` and streams chunks adaptively sized to the actual value bytes, freeing memory incrementally on both `etcd` and `kube-apiserver`.
- **Kubernetes v1.37 Integration**: Enabled by default at Beta (`EtcdRangeStream=true` in K8s v1.37+). `kube-apiserver` negotiates support at startup and falls back automatically to paginated unary `Range` if `etcd < v3.7` returns `Unimplemented`.
- **Verification Metric**: Confirm active streaming via `etcd_request_duration_seconds_count{operation="listStream"} > 0` on `kube-apiserver` metrics.

### 3.2 `v3.6` Memory/Throughput Gains & `v3.7` Index/Lease Optimizations

- **Snapshot Count & Raft Compaction (`v3.6`)**: Lowering default `--snapshot-count` from `100,000` to `10,000` retains roughly 10% as many in-memory Raft history records, cutting average memory usage by at least 50% across read/write ratios (`v3.6.0-rc.2` vs. `v3.5.20` benchmarks published by SIG-etcd). Cumulative micro-optimizations (including free-page query improvements) delivered ~10% average throughput gains (ranging from ~3% to ~28% across tested read/write ratios).
- **Keys-Only Index Reads (`v3.7`, `#21791`)**: `keys_only` Range requests (unless `SortTarget == VALUE`) now read strictly from `etcd`'s in-memory tree index without loading serialized values from `bbolt`.
- **Lease Resilience (`v3.7`)**: `LeaseRevoke` is prioritized during overload (`#20492`) so expired locks/leases clear promptly, while `FastLeaseKeepAlive` (`#20589`) skips waiting for the applied index on linearizable lease renewals.
- **Protobuf & Interval-Tree CPU Drops (`v3.7`)**: Replacing `gogo/protobuf` and `golang/protobuf` with `google.golang.org/protobuf` plus splitting the interval tree by right endpoint on matched left endpoints (`#19768`) reduces CPU overhead for concurrent watch-heavy Kubernetes control planes.

### 3.3 Robustness Testing & Correctness Milestones

SIG-etcd adopted systematic **robustness testing** (running concurrent traffic with injected failpoints and verifying full linearizability + Watch API invariants) and migrated CI to Kubernetes Prow. That harness surfaced and closed multi-year crash-consistency bugs (backported to `v3.5.x`), including non-atomic `consistent-index` updates under crash, single-node durability loss immediately after client ACK, and revision inconsistency when crashing mid-defragmentation.

## 4. Critical 2026 Security Advisories, Bugs & Upgrade Traps

Operators running Kubernetes, Talos Linux, or standalone `etcd` clusters should treat **`v3.7.5` / `v3.6.18` / `v3.5.37` (Dec 15, 2026)** as the minimum security and storage-integrity baseline:

| Release                              | Date         | Critical Fixes & Operational Impact                                                                                                                                                                                                                                                                                                  |
| ------------------------------------ | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v3.5.20+` prerequisite**          | May 2025     | **Mandatory hop before `v3.6.0`**: Upgrading from `v3.5.1`–`v3.5.19` directly to `v3.6.0` hits `issues/19557` and can fail cluster upgrade. Always upgrade to the latest `v3.5.x` patch first, run `etcdutl check v2store`, and never skip minor versions (`v3.5` -> `v3.6` -> `v3.7`).                                              |
| **`v3.7.1` / `v3.6.14` / `v3.5.33`** | Jul 23, 2026 | Fixed **RBAC watch-boundary key leak**, **unbounded `tlsListener.acceptLoop` handshake goroutines** (unauthenticated network DoS affecting K8s control planes; added `tlsHandshakeTimeout`), `clientv3` concurrent lease map panic, and uninitialized `snapshotLimitByte` default.                                                   |
| **`v3.7.2` / `v3.6.15` / `v3.5.34`** | Sep 22, 2026 | Fixed file-handle/advisory-lock leak in `purgeFile`, duplicate `RaftTerm` in `etcdctl endpoint status --write-out=fields`, and `MinimalEtcdVersion` WAL snapshot detection in `v3.7.2`.                                                                                                                                              |
| **`v3.7.3` / `v3.6.16` / `v3.5.35`** | Oct 22, 2026 | Fixed `v3.7` regressions (reverse-order `MsgApp` sends and keys-only `RangeStream` data race), `v3.6` mistyped Lease ID panic, eMudhra CA distrust, and `x/net`, `x/crypto`, `otel`, `klauspost/compress` CVEs.                                                                                                                      |
| **`v3.7.4` / `v3.6.17` / `v3.5.36`** | Nov 17, 2026 | Fixed `--force-new-cluster` permanent startup failure when backend consistent index exceeded WAL last index, `alarmStore` race (`atomic.Pointer`), `v3.7` startup panic replaying legacy v2 member-attribute WAL entries, and `v3.5` self-removed leader stale `ReadIndex`.                                                          |
| **`v3.7.5` / `v3.6.18` / `v3.5.37`** | Dec 15, 2026 | Fixed **RBAC authorization range bypass**, **short-TTL leases revoked early**, **missing `rafthttp` stream read/write deadlines**, Go `1.26.12` + `x/net v0.64.0` + OTel `v1.47.0` CVEs, and **`bbolt` (`v1.5.1`/`v1.4.4`/`v1.3.13`) free-page ID corruption** when deleting nested buckets plus overflow-page checks in `Tx.Check`. |

## 5. Talos Linux, Cloud VM & `developing-today/code` Relevance

### 5.1 Talos Linux v1.14+ / v1.15 Control-Plane Architecture

- **Default `v3.7.0+` & Port `2383` Split**: Starting in [Talos v1.14](https://github.com/siderolabs/talos/discussions/14126), Talos defaults to `etcd v3.7.0+` and serves HTTP-only endpoints (`/metrics`, `/health`, gRPC-gateway JSON) on a dedicated listener on **port `2383`** while keeping **port `2379`** pure gRPC. Separating HTTP from gRPC avoids Go `net/http` HTTP/2 server watch-stream starvation under TLS (`etcd-io/etcd#15402`, `golang/go#58804`).
- **Disk & Backup Hygiene**: `etcd` does **not** encrypt on-disk `bbolt` data or snapshots natively (Kubernetes Secret encryption at rest only encrypts Secret values). On the Threadripper homelab and Fleet clusters, keep `etcd` on dedicated low-latency NVMe (`etcd_disk_wal_fsync_duration_seconds` p99 `< 10 ms`), isolate an `etcd`-only CA (already default on Talos), encrypt every off-node snapshot (e.g., `talos-backup` / Sidero Omni), and periodically test restores (`etcdutl snapshot restore`).
- **Downgrade Safety Net**: With `v3.6+`, control-plane operators finally have a supported rollback path (`etcdctl downgrade validate` -> `etcdctl downgrade enable` -> rolling binary downgrade) instead of relying solely on cold snapshot restore if a minor upgrade triggers an unforeseen regression.

### 5.2 Actionable Recommendations for `Fleet`, `Super`, `Launchpad` & Homelab

1. **Pin `etcd >= v3.7.5` (or `v3.6.18` on `v3.6` clusters)**: Prioritize the Dec 15, 2026 patch release across Talos/Omni homelab and Fleet clusters to close the `bbolt` nested-bucket free-page corruption bug, RBAC range bypass, and missing `rafthttp` stream deadlines.
2. **Verify `EtcdRangeStream` on Kubernetes v1.37+**: Check `etcd_request_duration_seconds_count{operation="listStream"}` after upgrading Talos/Kubernetes to v1.37+ + `etcd v3.7.5` to confirm `kube-apiserver` is streaming watch-cache initialization instead of buffering full pages.
3. **Audit Tooling for `v3.6`/`v3.7` Breaking Changes**: Ensure backup/maintenance scripts use `etcdutl` (with the new `--timeout` flag) for offline `defrag` and `snapshot status`/`restore`, remove any `--experimental-*` flags, and scrape Talos `etcd` metrics from port `2383` (never relying on peer ports serving client requests).
4. **Control-Plane State vs. Application State**: Keep `etcd` strictly for Kubernetes/Talos control-plane metadata (sub-10 ms fsync, small-to-medium KV sets); for application-level replicated SQL/control state in `id`, `fleet`, or `launchpad`, continue favoring Turso/libSQL, `rqlite`, or CloudNativePG/Spanner as profiled in sibling Lane 4 entries.

## 6. Related Research Catalog Entries

- [`rqlite` v10.10.2 CDC & Raft-SQLite vs. Turso MVCC and `etcd` for Fleet and Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
- [Kubernetes 1.36 to 1.38: DRA, CGO-Free Kubelet, and Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Talos Linux 1.15 Hypervisor, TPM Lock, and Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- [Sidero Omni 1.14 to 1.15.1: FIPS, etcd CA Rotation, Host Pools, and SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- [FoundationDB 7.3 to 8.0 (2025–2026): Deterministic Simulation, PTree MVCC, Sharded RocksDB, Redwood, Backup v2, and Version Vectors (2026)](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
