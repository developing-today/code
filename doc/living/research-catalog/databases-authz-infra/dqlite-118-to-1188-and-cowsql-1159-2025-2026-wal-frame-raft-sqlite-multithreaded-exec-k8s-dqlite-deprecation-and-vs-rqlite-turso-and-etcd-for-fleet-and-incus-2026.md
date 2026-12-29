# Canonical `dqlite` (`v1.18.2`–`v1.18.8`) & `cowsql` (`v1.15.9`) (2025–2026): WAL-Frame Raft SQLite, Multithreaded Execution, `k8s-dqlite` Deprecation, and vs. `rqlite`, Turso & `etcd` for `Fleet` and Incus

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4`)
- **Series**: `research-library-lane4-b164-v1`
- **Status**: Living Reference (`2026-12-29`)
- **Related Issues**: `Refs #20785`

## 1. Executive Summary

**`dqlite`** (Canonical, Apache-2.0) and its community fork **`cowsql`** (created in August 2023 by `dqlite`'s original author under LGPLv3 with a static-linking exception) are embeddable C libraries that turn SQLite into a Raft-replicated, fault-tolerant cluster without running a separate database server ([`canonical/dqlite` Releases](https://github.com/canonical/dqlite/releases); [`cowsql/cowsql`](https://github.com/cowsql/cowsql); [FAUN — `cowsql` vs. SQLite (2026)](https://faun.dev/toolbox/cowsql-vs-sqlite/)). Rather than replicating SQL text statements like `rqlite`, both engines intercept SQLite at the VFS layer and replicate **WAL (Write-Ahead Log) frames** over `C-raft` and `libuv` ([ryware.dev — SQLite as a Distributed System, Dec 10, 2026](https://ryware.dev/blog/sqlite-as-a-distributed-system)).

Between July 2025 and November 2026, two major shifts reshaped their role in infrastructure stacks:

1. **`canonical/dqlite` matured substantially (`v1.18.2` → `v1.18.8`, Nov 24, 2026)**: Canonical enabled multithreaded execution (`#747`), removed disk mode (`#801`), removed WAL from snapshots (`#812`), added streaming LZ4 compression (`#804`), fixed big-page (`16 KB`/`64 KB`) multi-region shm mapping (`#839`), hardened message decoding and `FD_CLOEXEC`/`SOCK_CLOEXEC` leaks (`#878`, `#890`, `#893`), and bumped the shared library ABI in `v1.18.8` (`#924`).
2. **Kubernetes moved away from `k8s-dqlite` while Incus stayed on `cowsql`**: While MicroK8s `1.34`–`1.36` continued shipping `k8s-dqlite` (`v1.7.0` → `v1.8.1`), **Canonical Kubernetes `1.33+` explicitly added a `k8s-dqlite` deprecation warning during bootstrap** ([Canonical Kubernetes 1.33 Release Notes](https://documentation.ubuntu.com/canonical-kubernetes/latest/releases/charm/1.33/)). Meanwhile, **Incus `v7.8.0` (Dec 18, 2026)** and **Flatcar Container Linux** continue shipping `cowsql` (`v1.15.9`) for hypervisor cluster metadata ([Incus News, Dec 18, 2026](https://linuxcontainers.org/incus/news/); [Flatcar Releases](https://www.flatcar.org/releases)).

For `developing-today/code` (`Fleet`, `Super`, `Launchpad`, and homelab Incus/Talos clusters), `dqlite`/`cowsql` is a strong fit **only when embedding cluster metadata inside a Linux C/Go daemon** (such as Incus)—whereas `etcd` `v3.6`/`v3.7` remains superior for Kubernetes control planes, `rqlite` is cleaner for standalone cross-language Raft SQL, and `Turso`/`Litestream` win for edge/Wasm/Android read locality.

## 2. Architecture & History: WAL-Frame Raft vs. Statement Raft

Canonical began `dqlite` in 2017 to give LXD clusters a zero-external-daemon, HA SQLite control store, rewriting an early Go/`hashicorp/raft` prototype in C on top of `libuv` and `C-raft` ([HN — Dqlite architecture discussion](https://news.ycombinator.com/item?id=20836331); [FAUN — `dqlite` vs. Mycelite (2026)](https://faun.dev/toolbox/dqlite-vs-mycelite/)). In August 2023, `dqlite`'s original author forked it as **`cowsql`** when LXD split into Linux Containers' **Incus**.

### How WAL-Frame Replication Works

- **Custom SQLite VFS + Single Leader**: Only the elected Raft leader accepts writes. When a transaction commits, `dqlite`/`cowsql` intercepts the resulting **SQLite WAL page frames** through a custom VFS and appends them to the `C-raft` log. Once a quorum persists the entry, followers apply those exact binary page frames to their local SQLite databases ([ryware.dev, Dec 10, 2026](https://ryware.dev/blog/sqlite-as-a-distributed-system)).
- **Why WAL Frames Beat Statement Replication for SQL Semantics**: Because raw mutated pages are replicated instead of SQL strings, full multi-statement transactions and non-deterministic SQL functions (`RANDOM()`, `CURRENT_TIMESTAMP`, `sqlite_version()`) work identically across all nodes without a SQL rewriter—unlike `rqlite`, which must rewrite non-deterministic functions before appending SQL to Raft.
- **Custom Wire Protocol & Language Bindings**: Both expose a custom binary wire protocol tailored to SQLite types. Go is a first-class citizen (`go-dqlite` / `go-cowsql` exposing `database/sql`), whereas Rust, Zig, and other languages require FFI to `libdqlite`/`libcowsql` or community wire-protocol clients.

## 3. 2025–2026 Release Evolution (`dqlite v1.18.2`–`v1.18.8` & `cowsql v1.15.9`)

All `dqlite` milestones below are verified from [`canonical/dqlite` Releases](https://github.com/canonical/dqlite/releases):

| Release                            | Date (Verified)                   | Key Verified Architectural & Security Changes                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`dqlite v1.17.2`–`v1.17.4` LTS** | Feb 2025 – Jul 2, 2026            | Long-term support branch maintained in parallel with `1.18.x` for Ubuntu/MicroK8s/LXD stability.                                                                                                                                                                                                                                                                                                                                                  |
| **`dqlite v1.18.2`**               | Jul 14, 2025                      | Merged Raft barrier requests (`#742`), enabled foreign keys by default (`#782`), allowed `VACUUM` on main (`#734`), served shared memory via an in-memory file (`#790`), added `clang` `musl` builds (`#764`) and arm64 CI (`#793`), fixed prepared-statement use-after-free (`#762`) and post-leadership-loss connection hangs (`#758`, `#763`).                                                                                                 |
| **`dqlite v1.18.3-fixed`**         | Oct 7, 2025                       | **Major architecture release**: enabled **multithreaded execution** (`#747`), **removed disk mode** (`#801`), **removed WAL from snapshots** (`#812`), added **streaming LZ4 compression/decompression** (`#804`), tracked read index on databases (`#821`), fixed **multi-region shm mapping for big-page systems** (`#839`), added XFS `mtime` workaround (`#843`) and `delete_database` pragma (`#809`), fixed `RETURNING` semantics (`#798`). |
| **`dqlite v1.18.4`**               | Dec 4, 2025                       | Added post-mortem event trace (`#858`), zeroed barrier payload memory (`#860`), switched C11 fences to `__sync_synchronize` (`#862`), fixed UB on state transitions (`#865`), enabled big-buffer compression (`#869`).                                                                                                                                                                                                                            |
| **`dqlite v1.18.5`–`v1.18.7`**     | Jan – Jul 2, 2026                 | Restored reading `v1.16` snapshots (`#861`), prevented FD leaks across `exec` via `SOCK_CLOEXEC` (`#878`) and `MFD_CLOEXEC` (`#893`), hardened message decoding (`#890`), fixed null deref on early stop/handover (`#873`).                                                                                                                                                                                                                       |
| **`dqlite v1.18.8`**               | Nov 24, 2026                      | **Bumped shared library ABI version (`#924`)**; validated snapshot payload sizes in `decodeDatabase` (`#903`); fixed **unlimited catch-up-log batch size** (`#914`) and **out-of-order WAL-index region allocation** (`#909`); preserved `SQLITE_NULL` in `BOOLEAN`/`DATETIME` columns (`#883`); rejected row-returning writes before execution (`#923`); added Ubuntu `26.04`/`26.10` packaging (`#921`).                                        |
| **`cowsql v1.15.9`**               | Jul 2025 (active in 2026 distros) | Maintained by a very small team (~1 primary maintainer, lower bus factor than Canonical's funded team); remains the embedded Raft-SQLite datastore built and shipped by **Incus `v7.8.0` (Dec 2026)** and **Flatcar Container Linux** ([FAUN 2026](https://faun.dev/toolbox/cowsql-vs-sqlite/); [Incus News](https://linuxcontainers.org/incus/news/)).                                                                                           |

## 4. Comparative Matrix: `dqlite`/`cowsql` vs. `rqlite`, Turso & `etcd`

| Dimension                        | `dqlite` (`v1.18.8`) / `cowsql` (`v1.15.9`)                           | `rqlite` (`v10.10.2`)                                                     | Turso / `libSQL` / Litestream                        | `etcd` (`v3.6`–`v3.7.5`)          |
| -------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------- | --------------------------------- |
| **Deployment Model**             | Embeddable C library (`libuv` + `C-raft`) inside host process         | Standalone Go server binary                                               | Embedded local file + async HTTP/gRPC or S3 WAL sync | Standalone Go MVCC KV server      |
| **Replication Unit**             | Binary **SQLite WAL frames** over Raft quorum                         | **SQL statements** over HashiCorp Raft (rewrites non-deterministic calls) | Async WAL frame/page streaming (no Raft consensus)   | MVCC key-value Raft log (`bbolt`) |
| **Write Scaling**                | Single Raft leader; adding nodes adds HA copies, not write throughput | Single Raft leader                                                        | Single primary writer; edge read replicas            | Single Raft leader                |
| **License**                      | `dqlite`: Apache-2.0; `cowsql`: LGPLv3 + static-link exception        | MIT                                                                       | MIT / Apache-2.0                                     | Apache-2.0                        |
| **Platform & Portability**       | **Linux-only** (`libuv`/Linux VFS/shm); C ABI + Go bindings           | Cross-platform (Linux, macOS, Windows); HTTP/JSON API                     | Cross-platform, Wasm/OPFS & mobile/Android friendly  | Linux/Unix server clusters        |
| **Kubernetes Control Plane Fit** | **Declining**: `k8s-dqlite` deprecated in Canonical K8s `1.33+`       | Experimental via `kine`                                                   | Not a K8s control-plane store                        | **Gold standard** for K8s/Talos   |

## 5. Failure Modes, Operational Caveats & Cross-Platform / Wasm / Android Implications

- **In-Memory Footprint After Disk-Mode Removal (`dqlite v1.18.3`, `#801`)**: Removing disk mode simplifies the VFS and boosts latency, but binds practical database sizes to node RAM—making `dqlite` ideal for small control-plane metadata (tens to hundreds of MB), not multi-GB application datasets.
- **Shared-Library ABI & Packaging Churn (`v1.18.8`, `#924`)**: Dynamically linked `libdqlite` consumers must rebuild cleanly across ABI bumps, and Nix/container packaging must pin `libdqlite` + `sqlite3` + `libuv` + `lz4` versions together.
- **Catch-Up & Snapshot Stability**: Prior to `v1.18.8`, unlimited catch-up-log batch sizes (`#914`) and out-of-order WAL-index region allocations (`#909`) could destabilize lagging followers during recovery; operators running `dqlite` should upgrade to `v1.18.8` (or latest `1.17.x` LTS). Similarly, single-node `k8s-dqlite v1.8.1` users on MicroK8s `1.35.5` reported recurring operational stability issues in late 2026 ([`canonical/k8s-dqlite#364`](https://github.com/canonical/k8s-dqlite/issues/364)).
- **Fork Divergence & Bus Factor (`cowsql`)**: `cowsql` (`v1.15.9`) has not tracked all of Canonical's `1.18.x` multithreading, LZ4 streaming, and big-page shm improvements, and carries a single-maintainer bus factor—though Incus actively tests and builds it from source.
- **Wasm & Android Implications**: Neither `dqlite` nor `cowsql` targets `wasm32-unknown-unknown` or Android NDK (they rely on Linux `libuv`, `MFD_CLOEXEC`, `memfd`/shm, and server-side Raft peers). For browser Wasm (`Launchpad`) and Android (`id`), use local SQLite/Turso + sync or CRDTs rather than embedded Raft.

## 6. Concrete Relevance to `developing-today/code` (`Fleet`, `Super`, `Launchpad`, `Incus`, `Talos`)

1. **Do Not Use `k8s-dqlite` for Talos/Fleet Kubernetes Control Planes**: Canonical's own deprecation warning for `k8s-dqlite` in Canonical Kubernetes `1.33+` validates our existing choice of **`etcd` `v3.6`/`v3.7`** on **Talos Linux** for Kubernetes control planes.
2. **Understand `cowsql` as an Operational Dependency of Incus / IncusOS**: When evaluating **Incus `v7.8.0` / IncusOS + LINSTOR** for homelab virtualization, cluster metadata lives in embedded `cowsql` (`v1.15.9`). Treat Incus cluster nodes as an odd-numbered Raft quorum (`3` or `5` voting members) and back up the Incus global database directory before upgrades.
3. **Prefer `rqlite` or Turso Over Embedding `libdqlite` in Rust `Fleet`/`Super` Services**: Embedding `libdqlite` into Rust services (`Fleet`/`Super`) introduces a Linux-only C/autotools/FFI surface (`libuv`, `C-raft`, `lz4`, ABI bumps like `#924`) with no first-party Rust client. Use **`rqlite`** when standalone Raft-replicated SQL is needed over HTTP, or **Turso / Litestream** when single-writer + edge replicas suffice.

## 7. Verified Facts vs. Engineering Assessments

- **Verified Facts**: All `canonical/dqlite` `v1.17.2`–`v1.18.8` release dates, PR numbers (`#747`, `#801`, `#804`, `#812`, `#839`, `#878`, `#890`, `#893`, `#903`, `#909`, `#914`, `#924`), `cowsql` August 2023 fork origin, LGPLv3 static-linking exception, `v1.15.9` version in Flatcar/Incus `v7.8.0`, MicroK8s `k8s-dqlite v1.8.1`, and Canonical Kubernetes `1.33` `k8s-dqlite` deprecation warning are directly verified from the primary sources below.
- **Engineering Assessments**: Section 6's guidance to avoid embedding `libdqlite` in Rust `Fleet`/`Super` services and to keep Talos Kubernetes on `etcd` are architectural recommendations for `developing-today/code`.

## 8. Primary Sources & Cross-References

### Primary External Sources

- [`canonical/dqlite` — GitHub Releases (`v1.17.2` LTS through `v1.18.8`, Nov 24, 2026)](https://github.com/canonical/dqlite/releases)
- [`cowsql/cowsql` — GitHub Repository & README](https://github.com/cowsql/cowsql)
- [Canonical Kubernetes `1.33` Release Notes (`k8s-dqlite` deprecation warning)](https://documentation.ubuntu.com/canonical-kubernetes/latest/releases/charm/1.33/)
- [`canonical/microk8s` Releases (`v1.34`/`v1.35`, `k8s-dqlite v1.8.1`)](https://github.com/canonical/microk8s/releases)
- [`canonical/k8s-dqlite#364` — MicroK8s `1.35.5` / `k8s-dqlite v1.8.1` Issue](https://github.com/canonical/k8s-dqlite/issues/364)
- [Incus News — `v7.8.0` & `cowsql` Source Build (Dec 18, 2026)](https://linuxcontainers.org/incus/news/)
- [Flatcar Container Linux Releases (`cowsql 1.15.9`)](https://www.flatcar.org/releases)
- [ryware.dev — Should You Use SQLite as a Distributed System? (Dec 10, 2026)](https://ryware.dev/blog/sqlite-as-a-distributed-system)
- [FAUN — `cowsql` vs. SQLite (2026)](https://faun.dev/toolbox/cowsql-vs-sqlite/)
- [FAUN — `dqlite` vs. Mycelite (2026)](https://faun.dev/toolbox/dqlite-vs-mycelite/)

### Related Lane 4 Catalog Documents

- [`rqlite` `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for `Fleet` & Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
- [`etcd` `v3.6`–`v3.7.5` (2025–2026): RangeStream, `bbolt 1.5.1`, Security Fixes & Talos K8s `1.37` Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)
- [Incus `7.8` & IncusOS (2025–2026): Immutable Hypervisor, LINSTOR Driver, OVN ACLs & Routed Networks](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
- [Litestream `0.5` LTX VFS, Read Replicas & Turso vs. Cloudflare D1 for `id`, `Launchpad` & `Fleet`](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
- [Turso `0.8.4` & Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption & BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
- [vCluster `0.38` & Kamaji `26.12`: Multi-Tenant K8s `etcd`/`kine`/NATS & FOSS Artifact Boundaries](./vcluster-038-private-nodes-standalone-and-kamaji-2612-hosted-control-planes-2025-2026-multi-tenant-k8s-etcd-kine-nats-and-foss-artifact-boundaries-for-talos-cozystack-and-fleet-2026.md)
