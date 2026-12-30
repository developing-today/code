# `any-sync` & `any-store` (Anytype, 2025–2026): E2EE CRDT DAG Sync, DRPC over QUIC/Yamux, ACL Consensus Nodes, MIT vs. ASAL 1.0 Licensing Boundary, and Trade-Offs vs. Iroh 1.0, Willow, Automerge/Keyhive & Evolu for `id`

**Last audited**: 2026-12-29
**Lane**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
**Primary subjects**: [`anyproto/any-sync` (`MIT`)](https://github.com/anyproto/any-sync), [`anyproto/any-store`](https://github.com/anyproto/any-store?ref=blog.anytype.io), [`anyproto/anytype-heart` (`ASAL 1.0`)](https://github.com/anyproto/anytype-heart), [Anytype Protocol Overview](https://tech.anytype.io/any-sync/overview)

## Executive Summary

**`any-sync`** is the Go-based, `MIT`-licensed local-first synchronization protocol powering Anytype's cross-platform knowledge-base clients (`anytype-ts`, `anytype-kotlin`, `anytype-swift`), paired with **`any-store`**—a pure-Go (no CGO) local document engine with ACID transactions, indexes, full-text/vector search, and multi-process access ([`anyproto/any-sync`](https://github.com/anyproto/any-sync), [`anyproto/any-store`](https://github.com/anyproto/any-store?ref=blog.anytype.io), [Package `any-store` v2](https://github.com/orgs/anyproto/packages/container/package/any-store)). Active development continued straight through December 2026, adding `anytype-mcp` packaging into `anytype-heart` middleware archives, `any-store/v2` container/Go releases, and community all-in-one self-hosting via `grishy/any-sync-bundle` ([GitHub Topics: `anytype`](https://github.com/topics/anytype), [`anytype-heart`](https://github.com/anyproto/anytype-heart)).

For `developing-today/code` (`id`, `fleet`, `super`), auditing `any-sync` clarifies a crucial architectural contrast with our Rust-native **Iroh 1.0 + Willow + Automerge/Keyhive** stack:

1. **Clear Licensing Split (`MIT` Protocol vs. Non-OSI `ASAL 1.0` Middleware/Apps)**: `anyproto/any-sync` itself is permissively `MIT`-licensed ([`any-sync/LICENSE.md`](https://github.com/anyproto/any-sync/blob/main/LICENSE.md)), whereas Anytype's shared client middleware (`anytype-heart`) and desktop/mobile apps (`anytype-ts`, etc.) are licensed under the non-OSI **Any Source Available License 1.0 (ASAL 1.0)** ([`anytype-heart/LICENSE.md`](https://github.com/anyproto/anytype-heart/blob/develop/LICENSE.md), [Evolu Comparison](https://www.evolu.dev/docs/comparison)). Any `id` reuse would have to target `any-sync` directly (in Go) rather than `anytype-heart`.
2. **Encrypted CRDT DAGs + Centralized-Per-Network ACL Consensus**: Unlike pure-P2P capability systems (Willow Meadowcap or Automerge Keyhive), `any-sync` separates object data sync (`any-sync-node`) from strictly ordered ACL mutations (`any-sync-consensusnode` backed by a **MongoDB replica set**), making multi-user permission updates deterministic at the cost of heavier backend infrastructure ([Anytype Self-Hosting](https://tech.anytype.io/how-to/self-hosting)).
3. **Recommendation for `id` and `fleet`**: **Do not adopt `any-sync` as `id`'s primary sync substrate.** Its Go-only reference stack (requiring MongoDB RS + Redis + S3/MinIO across four daemons in standard topologies, plus no Rust/Wasm-first browser runtime) is a poor fit alongside our Rust/Wasm/Android `id` workspace. However, three concrete patterns from `any-sync` are worth studying for `id`: (a) dual **QUIC + TCP/Yamux** fallback beneath a single RPC layer (`DRPC`), (b) decoupling encrypted object-DAG sync from external content-addressed blob storage (`any-sync-filenode`), and (c) packaging a single-binary self-hostable relay/backup bundle (analogous to `grishy/any-sync-bundle`) for homelab/Talos users.

## 1. Protocol & Data-Model Architecture

### 1.1 Encrypted CRDT DAGs & Deterministic Head Merging

At the core of `any-sync`, each collaborative channel is an end-to-end encrypted **Space** containing digital objects represented as **Conflict-free Replicated Data Directed Acyclic Graphs (DAGs)** ([Anytype Protocol Overview](https://tech.anytype.io/any-sync/overview), [`anyproto/any-sync`](https://github.com/anyproto/any-sync)):

- **Root & Content-Addressed History**: Each object begins with a root change capturing initial state; every subsequent edit references parent change **Content IDs (CIDs)**, forming a complete, verifiable causal history.
- **Multi-Head Merging & Topological Sort**: Offline or concurrent edits across devices create multiple DAG heads. When a device writes a new change against a multi-head state, the change references all current heads to merge branches into a single unified head. When reconstructing state from multiple concurrent heads, `any-sync` walks CIDs and applies a deterministic **hash-based topological sort** to establish a total order across devices without central coordination ([Anytype Protocol Overview](https://tech.anytype.io/any-sync/overview)).
- **Zero-Knowledge Backup Nodes**: Space encryption keys are creator/user-controlled; sync and file nodes store and replicate ciphertext DAGs and blobs without decrypting space contents, enabling provider switching without losing access or history ([`anyproto/any-sync`](https://github.com/anyproto/any-sync)).

### 1.2 Transport & Wire Protocol (`DRPC` over QUIC + TCP/Yamux)

`any-sync` avoids heavyweight HTTP/2 gRPC overhead on node-to-node links by running **DRPC** (a lightweight Protobuf-based RPC protocol) over multiplexed streams carried by two interchangeable transports ([`any-sync-dockercompose` Wiki Sep 16, 2026](https://github.com/anyproto/any-sync-dockercompose/wiki/Configuration), [Issue #146](https://github.com/anyproto/any-sync-dockercompose/issues/146)):

- **QUIC (UDP)** (`quic://<host>:1011`, etc.) as the primary low-latency multiplexed transport.
- **TCP + Yamux** (`<host>:1001`, etc.) as a reliable fallback where UDP/QUIC is blocked by corporate or mobile firewalls.
- Configurable DRPC stream budgets (e.g., `drpc.stream.maxMsgSizeMb: 256`, `timeoutMilliseconds: 1000`) allow large DAG snapshots and batch sync responses over the same multiplexed peer connection.
- Note that client-to-middleware IPC inside Anytype desktop (`anytype-ts` ↔ `anytype-heart`) still uses local **gRPC** with generated Protobuf bindings (`ts-proto` / `protoc`), while network sync uses `any-sync` DRPC ([`anyproto/anytype-ts`](https://github.com/anyproto/anytype-ts)).

### 1.3 Local Storage Layer (`any-store`)

Paired with `any-sync`, [`anyproto/any-store`](https://github.com/anyproto/any-store?ref=blog.anytype.io) provides the local-first embedded object store:

- **Pure Go, No CGO**: Built in Go without CGO dependencies, aligned with SQLite's design while exposing Mongo-like document queries, secondary indexes, full-text and vector search, ACID transactions, and multi-process access ([`anyproto/any-store`](https://github.com/anyproto/any-store?ref=blog.anytype.io), [Package `any-store` v2](https://github.com/orgs/anyproto/packages/container/package/any-store)).
- **Ecosystem progression (2025–2026)**: Evolved from `v0.4.4` (used in `anytype-publish-renderer`) through `v1.0.3` (`anytype-cli`) to `github.com/anyproto/any-store/v2` in late 2026 ([`anytype-cli/go.sum`](https://github.com/anyproto/anytype-cli/blob/main/go.sum), [Package `any-store`](https://github.com/orgs/anyproto/packages/container/package/any-store)).

## 2. Backend Node Topology, ACL Consensus & Self-Hosting Trade-Offs

A full `any-sync` network splits responsibilities across **four Go daemons** ([`anyproto/any-sync`](https://github.com/anyproto/any-sync), [Anytype Self-Hosting](https://tech.anytype.io/how-to/self-hosting), [`any-sync-dockercompose` Usage](https://github.com/anyproto/any-sync-dockercompose/wiki/Usage)):

| Daemon                       | Role in `any-sync` Network                                                                                   | Backing Store Required                                           | Operational / Failure-Mode Notes                                                                               |
| :--------------------------- | :----------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| **`any-sync-node`**          | Stores encrypted spaces and CRDT DAG objects; handles peer sync and offline backup ("closed-laptop problem") | Local disk (`db/` directory)                                     | Typically deployed as 3 nodes (`any-sync-node-1..3`) in default `docker-compose` topology                      |
| **`any-sync-filenode`**      | Stores external encrypted files/blobs (IPFS/CID-addressed)                                                   | **S3-compatible object storage** (MinIO / SeaweedFS) + **Redis** | Keeps large binary assets out of CRDT DAG logs; requires separate S3 + Redis lifecycle                         |
| **`any-sync-coordinator`**   | Distributes signed network topology configuration (`nodeConf`) to peers and nodes                            | **MongoDB**                                                      | Nodes poll `networkUpdateIntervalSec`; config updates applied via `any-sync-confapply -n network.yml`          |
| **`any-sync-consensusnode`** | Monitors and validates **strictly ordered ACL changes** for shared spaces                                    | **MongoDB Replica Set** (even single-node RS mode)               | Mandatory for modern networks; prevents split-brain permission revocation, but ties ACL liveness to MongoDB RS |

### Critical Security & Operational Caveats

1. **Permissionless-by-Default Coordinator Exposure**: Anytype's official self-hosting documentation explicitly warns that `any-sync` networks are **permissionless**—anyone who knows the IP and port of a self-hosted coordinator node can connect, create new spaces, or download encrypted objects ([Anytype Self-Hosting](https://tech.anytype.io/how-to/self-hosting)). While ciphertext confidentiality holds via E2EE space keys, **storage-abuse and quota-exhaustion protection** requires network-level isolation (Tailscale/WireGuard/firewall) or custom access controls on homelab/Talos deployments.
2. **Heavy Infra Footprint vs. `any-sync-bundle`**: Running the official `any-sync-dockercompose` stack requires orchestrating 3 sync nodes, coordinator, filenode, consensusnode, MongoDB (replica set), Redis, and MinIO/SeaweedFS. To make personal/homelab self-hosting tractable, community project `grishy/any-sync-bundle` packages an all-in-one single-binary Go bundle for Linux/macOS/Docker/FreeBSD ([GitHub Topics: `anytype`](https://github.com/topics/anytype)).
3. **Go Toolchain & Client Binding Friction**: Because `any-sync` and `anytype-heart` are written in Go, Android (`anytype-kotlin`), iOS (`anytype-swift`), and Desktop (`anytype-ts`) embed or communicate with a Go middleware binary (`anytypeHelper` + generated Protobuf/gRPC stubs) rather than compiling natively into Rust or browser WebAssembly ([`anyproto/anytype-ts`](https://github.com/anyproto/anytype-ts)).

## 3. Comparative Matrix vs. Adjacent Lane 2 Protocols for `id`

| Dimension                           | `any-sync` + `any-store`                                             | Iroh 1.0 + Willow (Meadowcap)                                           | Automerge 3.6 + Keyhive + Subduction                                    | Evolu (Local-First E2EE SQLite)            |
| :---------------------------------- | :------------------------------------------------------------------- | :---------------------------------------------------------------------- | :---------------------------------------------------------------------- | :----------------------------------------- |
| **Core License**                    | `MIT` (`any-sync`); **`ASAL 1.0`** (`anytype-heart`/apps)            | `MIT` / `Apache-2.0` (Rust)                                             | `MIT` (Rust + Wasm)                                                     | `MIT` (TypeScript + SQLite)                |
| **Language & Wasm/Mobile Fit**      | Go (CGO-free `any-store`); desktop/mobile wrap Go middleware         | Rust-native (`id` primary language); Wasm + Android JNI/UniFFI          | Rust-native + Wasm + Go/Py interop                                      | TypeScript / browser / React Native        |
| **Transport**                       | DRPC over **QUIC + TCP/Yamux**                                       | **QUIC** (Iroh 1.0 QNT NAT traversal + relays)                          | Subduction / Hyper / Iroh 1.0 / Durable Objects                         | WebSocket multi-relay + RBSR               |
| **Data & Sync Model**               | Encrypted CRDT DAGs (CID-linked, hash topological sort)              | 3D namespace/subspace/path **RBSR** + Willow25 + Bao slices             | Hexane columnar CRDT + Sedimentree sync                                 | E2EE SQLite + CRDT timestamps + RBSR       |
| **ACL / Key Rotation**              | **`any-sync-consensusnode`** (strictly ordered log via MongoDB RS)   | **Meadowcap** (offline-verifiable capability chains; no consensus node) | **Keyhive** (BeeKEM / CGKA decentralized group E2EE; no consensus node) | Symmetric/PQC per-owner relay sync         |
| **Self-Hosted Relay Weight**        | Heavy (4 Go daemons + MongoDB RS + Redis + S3; or `any-sync-bundle`) | Lightweight single Rust relay / always-on Iroh peer                     | Lightweight Subduction / Cloudflare Durable Objects                     | Lightweight stateless relay                |
| **Fit for `developing-today/code`** | Reference patterns only (dual QUIC/TCP, external filenode)           | **Primary substrate** for `id` P2P transport & blob/range sync          | **Primary substrate** for `id` rich collaborative CRDT + E2EE groups    | Strong reference for SQLite-first web apps |

### Cross-Links to Adjacent Research Catalog Entries

- **Iroh 1.0 Transport & Relays**: See [Iroh 1.0 Wire API Stability & QNT NAT Traversal](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md) and [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md).
- **Willow & Capability-Based Sync**: See [Willow Protocol & Meadowcap Final 2026 (3D RBSR & Willow25)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md).
- **Automerge & Decentralized Group E2EE**: See [Automerge 3.6, Repo 3.0 GA, Keyhive & Subduction (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md).
- **Alternative Local-First Encrypted Stores**: See [Evolu Local-First E2EE SQLite & RBSR Multi-Relay](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [WNFS 0.3.0 Private Forest & Skip-Ratchet](./wnfs-030-webnative-file-system-private-forest-hamt-rsa-nameaccumulator-skip-ratchet-and-car-mirror-vs-iroh-willow-and-keyhive-for-id-2026.md), and [Fireproof Encrypted Prolly Tree & Merkle Clock](./fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026.md).

## 4. Concrete Actionable Takeaways for `id` & `fleet`

1. **Preserve strict OSI-open boundaries**: Avoid depending on `anytype-heart` (`ASAL 1.0`); if interoperability with Anytype vaults is ever desired for `id` import/export, interact via `anytype-cli`, the local OpenAPI/MCP surface (`anytype-mcp`), or MIT-licensed `any-sync` wire primitives only.
2. **Keep `id`'s ACL layer consensus-free**: `any-sync-consensusnode` demonstrates the operational tax of requiring a MongoDB replica set just to serialize ACL revocations. Continuing with **Keyhive (BeeKEM)** / **Meadowcap** keeps `id` genuinely offline-capable and deployable on lightweight single-binary relays or Cloudflare Durable Objects.
3. **Adopt single-binary self-hosting ergonomics**: The popularity of `grishy/any-sync-bundle` over the 7-container `any-sync-dockercompose` stack is a direct UX lesson for `id` and `fleet`—any self-hosted backup/sync peer we ship for Talos or personal servers should collapse into one static binary with embedded local storage rather than requiring external MongoDB + Redis + MinIO.
4. **Enforce network-level admission on backup peers**: Unlike `any-sync`'s permissionless-by-default coordinator, `id`'s always-on backup peer should require explicit peer-ID allowlists or capability tokens (UCAN / Meadowcap) before accepting ciphertext storage writes.

## 5. Sources & References

- [GitHub `anyproto/any-sync` — Protocol Repository](https://github.com/anyproto/any-sync)
- [GitHub `anyproto/any-sync` — `LICENSE.md` (MIT License)](https://github.com/anyproto/any-sync/blob/main/LICENSE.md)
- [Anytype Tech Docs — Protocol Overview (`any-sync`)](https://tech.anytype.io/any-sync/overview)
- [Anytype Tech Docs — Open Repos](https://tech.anytype.io/)
- [Anytype Tech Docs — Node Configuration](https://tech.anytype.io/any-sync/configuration)
- [Anytype Tech Docs — Self-Hosting Guide (`any-sync-consensusnode`, MongoDB RS, Redis, S3)](https://tech.anytype.io/how-to/self-hosting)
- [GitHub `anyproto/any-store` — Pure Go Local Document Store](https://github.com/anyproto/any-store?ref=blog.anytype.io)
- [GitHub Packages `anyproto/any-store` (`v2`, Aug 19, 2026)](https://github.com/orgs/anyproto/packages/container/package/any-store)
- [GitHub `anyproto/anytype-cli` — `go.sum` (`any-store v1.0.3`)](https://github.com/anyproto/anytype-cli/blob/main/go.sum)
- [GitHub `anyproto/anytype-heart` — Shared Client Middleware (`ASAL 1.0`, `anytype-mcp`)](https://github.com/anyproto/anytype-heart)
- [GitHub `anyproto/anytype-heart` — `LICENSE.md` (Any Source Available License 1.0)](https://github.com/anyproto/anytype-heart/blob/develop/LICENSE.md)
- [GitHub `anyproto/anytype-ts` — Desktop Client & gRPC/Protobuf Workflow](https://github.com/anyproto/anytype-ts)
- [GitHub `anyproto/any-sync-dockercompose` Wiki — Configuration (QUIC UDP & TCP Yamux, Sep 16, 2026)](https://github.com/anyproto/any-sync-dockercompose/wiki/Configuration)
- [GitHub `anyproto/any-sync-dockercompose` Wiki — Usage (Apr 7, 2026)](https://github.com/anyproto/any-sync-dockercompose/wiki/Usage)
- [GitHub `anyproto/any-sync-dockercompose` Issue #146 — DRPC Stream Settings](https://github.com/anyproto/any-sync-dockercompose/issues/146)
- [GitHub Topics: `anytype` (`any-sync`, `grishy/any-sync-bundle`, `anytype-mcp`, Dec 2026)](https://github.com/topics/anytype)
- [Evolu Docs — Local-First Comparison (`any-sync` vs. `anytype-heart` OSI boundary)](https://www.evolu.dev/docs/comparison)
