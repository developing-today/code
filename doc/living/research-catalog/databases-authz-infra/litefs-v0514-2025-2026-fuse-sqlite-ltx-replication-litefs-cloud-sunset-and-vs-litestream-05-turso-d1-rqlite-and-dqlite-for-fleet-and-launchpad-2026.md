# LiteFS (`v0.5.14`, 2025–2026): FUSE-Based SQLite LTX Replication, LiteFS Cloud Sunset, and Comparison vs. Litestream 0.5, Turso, Cloudflare D1, `rqlite`, and `dqlite` for `Fleet` & `Launchpad`

- **Category:** Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status:** Living research brief (December 2026)
- **Primary References:**
  - [`superfly/litefs` Releases (GitHub, Apache-2.0)](https://github.com/superfly/litefs/releases) — Latest verified release `v0.5.14` (Apr 22, 2025)
  - [Kanopy Labs — SQLite for Production: Turso vs. LiteFS vs. Cloudflare D1 in 2026 (Dec 4, 2026)](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1) — Current 2026 pricing, maintenance status, and latency/consistency trade-offs
  - [Litestream Official Alternatives (`litestream.io`)](https://litestream.io/alternatives/) & [Onidel — LiteFS vs. Litestream vs. `rqlite` vs. `dqlite`](https://onidel.com/blog/sqlite-replication-vps-2025)
- **Related Catalog Articles:**
  - [Litestream 0.5 LTX VFS Read Replicas & Supabase/Turso Acquisition vs. Cloudflare D1](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
  - [Turso/Limbo Rust SQLite & Cloudflare D1 Read Replication](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
  - [Turso Sync (2026): Logical CDC Push/Pull, Partial Sync & `CVE-2026-85698`](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)
  - [`rqlite` v10.10.2 CDC & Raft SQLite vs. Turso MVCC & `etcd`](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
  - [`dqlite` `v1.18`–`v1.18.8` & `cowsql` `v1.15.9`: WAL-Frame Raft SQLite](./dqlite-118-to-1188-and-cowsql-1159-2025-2026-wal-frame-raft-sqlite-multithreaded-exec-k8s-dqlite-deprecation-and-vs-rqlite-turso-and-etcd-for-fleet-and-incus-2026.md)
  - [Fly Corrosion `v1.0.0`: Gossip SQLite (`cr-sqlite` CRDTs) & `quinn` QUIC](./fly-corrosion-v100-2025-2026-gossip-sqlite-cr-sqlite-crdts-foca-swim-quinn-quic-pgwire-and-antithesis-dst-for-fleet-and-id-2026.md)
  - [Cloudflare Durable Objects (Dec 2026): SQLite Cold-Storage Export, 30-Day PITR & Container Caveats](./cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md)

## 1. Executive Summary

**LiteFS** (`superfly/litefs`, Apache-2.0) is Fly.io's FUSE-based distributed filesystem for replicating standard SQLite databases from a single primary node to read-only replicas with sub-millisecond local reads. While architecturally clever — intercepting SQLite page writes transparently via FUSE and shipping immutable **LTX** transaction files — LiteFS's ecosystem trajectory shifted sharply in 2024–2026:

1. **LiteFS Cloud Sunset & Low-Cadence Maintenance:** Fly.io sunset its managed **LiteFS Cloud** backup service in 2024. The open-source binary (`v0.5.14`, Apr 22, 2025) remains functional and still labeled beta, with Fly staff noting it receives limited updates ([Kanopy Labs Dec 4, 2026](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1); [`superfly/litefs` Releases](https://github.com/superfly/litefs/releases)).
2. **Its Best Idea (LTX) Migrated Into Litestream `0.5.x`:** Litestream `0.5.0` (Oct 2025+) adopted the same **LTX** page-set file format for continuous WAL streaming, point-in-time recovery, compaction, and **`litestream-vfs`** read-only replicas streamed directly from object storage (S3/R2) — without needing a kernel FUSE driver or Consul lease cluster ([Litestream Alternatives](https://litestream.io/alternatives/)).
3. **Clear Verdict for `developing-today/code` (`Fleet`, `Launchpad`, `id`):** Do **not** adopt LiteFS on Talos Linux or Cloudflare. Its kernel FUSE (`/dev/fuse`) requirement, Consul/static lease coupling, and Fly.io-centric write-replay ergonomics make it a poor match for immutable Talos pods and impossible in Wasm/Workers. Use **Litestream `0.5.x` + R2** for single-writer SQLite DR/read-replicas, **Cloudflare D1 (Sessions API)** or **Durable Objects SQLite** on the edge, **`rqlite` v10** for Raft-replicated control-plane SQLite, and **Turso / Iroh** for embedded/local-first workloads.

## 2. LiteFS Architecture & Failure Modes

### 2.1 FUSE Passthrough & LTX Transaction Shipping

- **Filesystem-Level Interception:** LiteFS mounts a FUSE filesystem in front of SQLite. Application code opens a regular SQLite file path with zero driver changes. When SQLite commits a transaction (journal or WAL checkpoint), LiteFS captures the dirty pages, assigns a monotonic **TXID** and rolling checksum, and emits an **LTX** file ([Kanopy Labs Dec 4, 2026](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1)).
- **Primary Lease (`Consul` vs. `static`):** Exactly one node holds the write lease at any time — either dynamically via **Consul** (for automatic failover) or pinned via a **static** lease (simplest, manual failover). Replicas stream LTX frames from the primary and serve local reads in microseconds.
- **Write Forwarding (`fly-replay` / Built-in HTTP Proxy):** Because replicas are read-only, writes hitting a replica must either be redirected to the primary region (e.g., Fly's `fly-replay` header) or proxied via LiteFS's built-in HTTP proxy (~50–150 ms cross-region round trip while waiting for TXID catch-up on the replica).

### 2.2 Operational & Cross-Platform Trade-Offs

- **FUSE Driver in Production:** Running a userspace FUSE daemon on the hot path of every database syscall adds crash-blast radius (if `litefs` exits, the mount goes stale) and requires `/dev/fuse` + elevated container capabilities (`SYS_ADMIN` or FUSE device plugin) — an anti-pattern on hardened, immutable **Talos Linux** Kubernetes nodes.
- **No Wasm / Android / Browser Portability:** FUSE is Linux-kernel-bound; unlike Turso/libSQL, Cloudflare D1, or Litestream's VFS, LiteFS cannot run inside Cloudflare Workers, browsers, or Android sandboxes.
- **Backup Gap Post-LiteFS Cloud:** Because LiteFS Cloud was shut down in 2024, self-hosted deployments must pair LiteFS with external S3/R2 backups (often running Litestream alongside it anyway).

## 3. Comparative Matrix: Distributed SQLite Landscape (Late 2026)

| System                             | Replication Mechanism                                           | Consistency & Failover                                                                   | Object Storage / R2 Fit                                            | Ops Footprint & Portability                                |
| :--------------------------------- | :-------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :----------------------------------------------------------------- | :--------------------------------------------------------- |
| **LiteFS (`v0.5.14`)**             | Linux FUSE passthrough -> LTX files                             | Single-writer (Consul/static lease); local read replicas                                 | Requires separate S3/R2 backup (LiteFS Cloud sunset 2024)          | Medium-High (`~30–50 MB` RAM + FUSE + Consul; Fly-centric) |
| **Litestream `0.5.x`**             | Async WAL -> LTX to object storage + `litestream-vfs`           | Eventual DR + read-only VFS replicas; manual failover                                    | Native S3 / R2 / GCS / Azure                                       | Low (`~10–20 MB` RAM, single binary, no FUSE)              |
| **Cloudflare D1**                  | SQLite inside Durable Objects + global read replicas (Apr 2025) | Single primary DO; sequential consistency via Sessions API                               | Native Cloudflare edge ($5/mo Workers Paid: 25B reads, 50M writes) | Zero ops on Cloudflare; Workers-native                     |
| **Turso (`libsql` / Rust SQLite)** | WAL frame streaming / embedded replicas / Turso Sync            | Primary region writes + local µs embedded reads; `BEGIN CONCURRENT` MVCC in Rust rewrite | Managed Turso Cloud (Supabase acquisition announced Oct 2, 2026)   | Low on servers; portable to Rust/edge/mobile               |
| **`rqlite` (`v10.10.x`)**          | SQLite over Raft log + HTTP API                                 | Linearizable / configurable reads; automatic Raft failover                               | Snapshot/backup to S3; CDC streaming                               | Medium (`~50–100 MB` RAM, requires HTTP API)               |
| **`dqlite` (`v1.18.x`)**           | WAL-frame Raft in C (`cowsql`)                                  | Linearizable Raft consensus (3/5/7 nodes)                                                | No built-in object storage                                         | High (C/Go embedding; used by Incus)                       |

_(Sources: [Kanopy Labs Dec 4, 2026](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1); [Onidel Oct 2025](https://onidel.com/blog/sqlite-replication-vps-2025); [TheProtec Oct 2026](https://www.theprotec.com/blog/distributed-sqlite-replication-rqlite-turso-litestream/).)_

## 4. Concrete Recommendations for `Fleet`, `Launchpad`, and `id`

1. **Skip LiteFS on Talos `Fleet` Clusters:** Avoid introducing `/dev/fuse` privileged mounts or a Consul lease cluster on Talos Linux. For single-writer SQLite services on `Fleet`, use **Litestream `0.5.x` streaming LTX to Cloudflare R2** (see [Litestream 0.5 LTX VFS](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)); for multi-node HA control state, use **`rqlite` v10** or **CloudNativePG on LINSTOR**.
2. **Use Cloudflare D1 (Sessions API) or Durable Objects SQLite for `Launchpad`:** For edge-hosted apps, D1's free global read replication (Sessions API) and Durable Objects' 30-day PITR + cold-storage export eliminate the need for FUSE-based edge SQLite clustering.
3. **Adopt LTX Concepts, Not FUSE:** If `id` or `Fleet` ever implements incremental SQLite snapshot shipping to R2, standardize on the **LTX** page-set archive format (shared by LiteFS and Litestream `0.5.x`) via a SQLite VFS or WAL reader rather than a kernel FUSE interceptor.
