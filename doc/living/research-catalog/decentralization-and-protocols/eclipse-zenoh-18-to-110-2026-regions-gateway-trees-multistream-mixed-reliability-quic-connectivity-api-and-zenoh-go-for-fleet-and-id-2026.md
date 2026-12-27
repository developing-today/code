# Eclipse Zenoh 1.8–1.10 (2026): Regions Gateway Trees, Multistream & Mixed-Reliability QUIC, Connectivity API, Waitable SHM, and `zenoh-go`

- **Category**: Decentralization & Protocols — Pub/Sub, Queryables & Edge Mesh Fabrics
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [`eclipse-zenoh/zenoh`](https://github.com/eclipse-zenoh/zenoh/releases) (Eclipse Foundation incubating project, dual-licensed EPL-2.0 / Apache-2.0)
- **Related Program**: Research Library (`#20785`), `fleet`, `super`, `id`, Homelab Mesh
- **Companion Catalog Entries**:
  - [Eclipse Zenoh 1.5–1.7 (2025–2026): Rust Pub/Sub, Queryables, Zero-Copy SHM, Mixed-Reliability QUIC, and Zenoh-Pico](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
  - [Eclipse Zenoh SHM and QUIC vs. NATS for Fleet and Homelab](./eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md)
  - [NATS Server 2.15.4: Post-Quantum ML-DSA-44/X-Wing Auth Callout, JetStream Durability, and Jan 2027 Release Policy](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
  - [Iroh 1.5–1.7: Post-Quantum X25519MLKEM768, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [rust-libp2p 0.55–0.57: Rust 2024, Modular Swarm, AutoNAT, DCUtR, Gossipsub, Wasm Transports, and Iroh Tradeoffs](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md)
  - [Reticulum (`RNS 1.0`) and `LXMF` Rust Ecosystem](./reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md)

## Executive Summary

Between March and October 2026, **Eclipse Zenoh** advanced from `1.8.x` (*Kiyohime*) through `1.9.x` (*Longwang*) to `1.10.2` (*Mucalinda*), shipping four foundational changes that reshape how Zenoh fits into `fleet`, `super`, `id`, and homelab topologies:

1. **Regions (`1.9.0`)**: Replaces the fixed three-tier router/peer/client hierarchy with arbitrary-depth north/south gateway region trees, bounding discovery overhead at leaf tiers.
2. **Multistream & Mixed-Reliability QUIC (`1.9.0`)**: Maps each Zenoh priority level to its own QUIC stream (`multistream=1`) to eliminate head-of-line blocking, combines reliable QUIC streams with best-effort QUIC datagrams on a single connection (`mixed_rel=1`), and adds reliable UDP via unsecure QUIC.
3. **Connectivity API (`1.8.0`) & Waitable Transport SHM (`1.10.0`)**: Replaces admin-space polling with first-class transport/link introspection (`SessionInfo::transports()`, `links()`, event listeners) and awaitable/blocking transport SHM provider startup across Rust, C, and C++.
4. **Hardening & Polyglot Reach (`1.9.0`–`1.10.2`)**: Enables `unsafe_op_in_unsafe_fn` across the Rust codebase after a 3-round `unsafe` audit, hardens codec/buffer parsing bounds, introduces an official SoftBank-sponsored Go binding (`zenoh-go` over `zenoh-c`), adds FreeBSD support, and adds a QUIC option to disable UDP segmentation offload (GSO/USO).

## Release Timeline (Mar – Oct 2026)

| Release | Codename | Date | Verified Highlights |
| :--- | :--- | :--- | :--- |
| **`1.8.x`** | *Kiyohime* | 2026-03-18 | First-class Connectivity API (`SessionInfo::transports()`, `links()`, `transport_events_listener()`, `link_events_listener()`) across Rust, C, C++, Python, TypeScript, and Zenoh-Pico ([Zenoh 1.8.x](https://zenoh.io/blog/2026-03-18-zenoh-kiyohime/)). |
| **`1.9.x`** | *Longwang* | 2026-04-17 | **Regions** arbitrary-depth north/south gateway trees (`region_name`, `[[gateway.south]]` filters with `negated = true`); **Multistream QUIC** (`multistream=[auto\|0\|1]`); **Mixed-Reliability QUIC** (`mixed_rel=[0\|auto\|1]`); reliable UDP via unsecure QUIC; official **`zenoh-go`** binding (CGo over `zenoh-c`); 3-round `unsafe` review + `unsafe_op_in_unsafe_fn` enabled by default ([Zenoh 1.9.x](https://zenoh.io/blog/2026-04-16-zenoh-longwang/), [Releases](https://github.com/eclipse-zenoh/zenoh/releases)). |
| **`1.10.0`** | *Mucalinda* | 2026-08-18 | **Waitable transport SHM provider** (`ShmProviderState` implements `Wait` and `IntoFuture` in Rust; `z_obtain_shm_provider(blocking)` in Zenoh-C; `Session::obtain_shm_provider(bool blocking = false)` in Zenoh-Cpp), eliminating user polling loops for lazy transport SHM startup ([Zenoh 1.10.x](https://zenoh.io/blog/2026-08-17-zenoh-1.10/)). |
| **`1.10.2`** | *Mucalinda* | 2026-10-28 | FreeBSD support (`#2087`); QUIC endpoint option to disable UDP segmentation offload (`#2853`); codec/buffer bounds-hardening fixes (`#2594`, `#2595`, `#2605`, `#2606`); Rust `1.75` MSRV compatibility preserved (`#2828`, `#2837`); `webpki-roots` `1.0.10` ([Releases](https://github.com/eclipse-zenoh/zenoh/releases)). |

## Architectural Deep Dive

### 1. Regions: Arbitrary-Depth Gateway Trees (`1.9.0`)

Prior to `1.9.0`, Zenoh deployments were constrained to a fixed router/peer/client topology. **Regions** generalize every Zenoh node into a gateway capable of organizing remotes into north/south subregions of arbitrary depth ([Zenoh 1.9.x](https://zenoh.io/blog/2026-04-16-zenoh-longwang/)):

- **Discovery Scoping**: The tree root tracks global entities while leaf regions only maintain local discovery state, reducing control-plane churn in multi-site or edge-to-core meshes.
- **Declarative Filtering**: Nodes declare an optional `region_name` (UTF-8, up to 32 bytes) and classify southbound remotes via `[[gateway.south]]` rules matching `region_names`, `interfaces` (e.g., `wlan0`), `modes` (`router`/`peer`), or `zids`, including `negated = true` ("match everything except `backbone`") filters.
- **Backwards Compatibility**: The `"auto"` preset (`gateway.south = "auto"`) reproduces pre-regions router/peer/client behavior out of the box.

### 2. Multistream and Mixed-Reliability QUIC (`1.9.0`–`1.10.2`)

Zenoh `1.9.0`–`1.10.2` substantially upgrades its QUIC transport for mixed telemetry and control-plane workloads ([Zenoh 1.9.x](https://zenoh.io/blog/2026-04-16-zenoh-longwang/), [Releases](https://github.com/eclipse-zenoh/zenoh/releases)):

- **Per-Priority Stream Multiplexing (`multistream=1`)**: Each Zenoh priority level maps to a dedicated QUIC stream (`quic/127.0.0.1:7447?multistream=1`), preventing bulk telemetry traffic from head-of-line blocking control or health-check messages.
- **Mixed Reliability (`mixed_rel=1`)**: Combines `Reliability::Reliable` over QUIC streams with `Reliability::BestEffort` over QUIC datagrams on the same connection—directly useful for real-time state updates paired with reliable RPC/queryables.
- **Reliable UDP via Unsecure QUIC (`#2430`)**: Allows LAN/loopback/isolated-VLAN deployments to reuse QUIC congestion control and framing without TLS overhead when transport encryption is handled at another layer (such as WireGuard).
- **USO Disable Knob (`#2853` in `1.10.2`)**: Adds a QUIC endpoint option to disable UDP segmentation offload for NICs, virtual bridges, or OS kernels where GSO/USO causes packet drops or MTU pathologies.

### 3. Connectivity API (`1.8.0`) & Waitable Transport SHM (`1.10.0`)

- **First-Class Transport & Link Observability**: Rather than scraping internal admin-space topics, `SessionInfo::transports()` and `links()` expose directly connected ZIDs, node roles (`whatami`), QoS/multicast flags, protocols (`tcp`, `quic`, etc.), and endpoints, with reactive `transport_events_listener()` and `link_events_listener()` hooks across Rust, C, C++, Python, TypeScript, and Zenoh-Pico ([Zenoh 1.8.x](https://zenoh.io/blog/2026-03-18-zenoh-kiyohime/)).
- **Waitable Transport SHM Provider**: Zenoh initializes its runtime-owned shared-memory transport provider lazily. In `1.10.0`, `ShmProviderState` embeds an initialization completion channel implementing both `Wait` and `IntoFuture` (`blocking` flag in C/C++), letting co-located services await zero-copy SHM readiness cleanly instead of spinning in custom sleep/retry loops ([Zenoh 1.10.x](https://zenoh.io/blog/2026-08-17-zenoh-1.10/)).

### 4. Security, Memory Safety & Polyglot Notes (`1.9.0`–`1.10.2`)

- **`unsafe` Audit & Codec Bounds**: Three consecutive `unsafe fn` review passes (`#2396`, `#2503`, `#2505`) enabled `unsafe_op_in_unsafe_fn` by default (`#2518`), paired with defensive codec/buffer fixes rejecting oversized `zslice` reads (`#2594`), undersized query bodies (`#2595`), extension-count truncation (`#2605`), and impossible scouting locator counts (`#2606`) ([Releases](https://github.com/eclipse-zenoh/zenoh/releases)).
- **Go Binding (`zenoh-go`) Caveat**: While `zenoh-go` (`github.com/eclipse-zenoh/zenoh-go`, SoftBank-sponsored) provides idiomatic Go APIs, it wraps `zenoh-c` via **CGo** and requires `zenoh-c` built with `-DZENOHC_BUILD_WITH_UNSTABLE_API=ON` ([Zenoh 1.9.x](https://zenoh.io/blog/2026-04-16-zenoh-longwang/)). Teams wanting pure-Go static binaries without CGo still face friction compared to NATS Go clients.
- **Unstable API Surface**: Both the Connectivity API (`1.8.0`) and transport-managed SHM provider (`1.10.0`) remain behind Zenoh's `unstable` feature flag, meaning minor-version API adjustments remain possible.

## Protocol Comparison for `developing-today/code`

| Dimension | Eclipse Zenoh `1.10` | NATS Server `2.15` | Iroh `1.7` |
| :--- | :--- | :--- | :--- |
| **Core Model** | Pub/Sub + Queryables + Zero-Copy SHM | Brokered Pub/Sub + JetStream KV/Object Store | P2P QUIC Endpoint Mesh + Modular Protocols |
| **Topology Scaling** | Arbitrary-depth **Regions** gateway trees (`1.9+`) | Leaf nodes + Superclusters + JetStream Raft | Direct NAT holepunching + Relays + Pkarr/DHT |
| **QUIC Features** | Multistream per-priority + Mixed-Reliability datagrams + USO disable | TCP/WebSocket/Leafnode (no native QUIC client mesh) | Native QUIC (`noq`), multipath, X25519MLKEM768 PQ default |
| **Zero-Copy Local IPC** | Built-in waitable Transport SHM (`1.10+`) | No (loopback TCP/Unix sockets) | No (QUIC streams/datagrams) |
| **Post-Quantum Auth/KEX** | Standard TLS / `webpki-roots` (no built-in ML-DSA NKeys) | ML-DSA-44 NKeys + X-Wing auth callout (`2.15.4`) | X25519MLKEM768 enabled by default (`1.7`) |
| **Best Fit in This Repo** | Co-located homelab/`fleet` IPC (SHM) + hierarchical edge telemetry + mixed-reliability QUIC | Durable work queues, JetStream KV leases, PQ-signed multi-tenant `super`/`fleet` control planes | Internet-facing NAT-traversed P2P sync for `id` mobile/desktop/web |

## Actionable Recommendations for `developing-today/code`

1. **Use Zenoh `1.10.2+` Regions for Homelab-to-Edge Telemetry Trees**: Map homelab clusters (`region_name = "homelab"`) and remote edge/IoT nodes into explicit `[[gateway.south]]` regions so leaf nodes avoid receiving full backbone discovery tables.
2. **Adopt `multistream=1` + `mixed_rel=1` Over WireGuard/WAN Links**: Separate high-priority control/RPC queryables from best-effort sensor/telemetry streams on a single QUIC transport, and keep the `1.10.2` USO-disable knob ready if virtualized NICs (e.g., XCP-ng/Linux bridges) exhibit UDP offload drops.
3. **Adopt Waitable SHM for Co-Located Rust Services**: Replace any polling startup loops for co-located `fleet`/homelab Rust processes with `ShmProviderState` `.await` in `1.10.x`.
4. **Keep NATS `2.15` for Durable JetStream & PQ Auth, Iroh `1.7` for NAT-Traversed `id` Peers**: Zenoh `1.10` complements rather than replaces NATS (durable Raft streams/KV + ML-DSA NKeys) and Iroh (internet NAT traversal + `iroh-blobs` verified streaming).

## Primary Sources

- [Zenoh 1.8.x: Kiyohime Release Blog (2026-03-18)](https://zenoh.io/blog/2026-03-18-zenoh-kiyohime/) — First-class Connectivity API (`transports()`, `links()`, transport/link event listeners across Rust, C, C++, Python, TypeScript, Zenoh-Pico).
- [Zenoh 1.9.x: Longwang Release Blog (2026-04-17)](https://zenoh.io/blog/2026-04-16-zenoh-longwang/) — Regions gateway trees (`region_name`, `[[gateway.south]]`, `negated = true`), Multistream QUIC, Mixed-Reliability QUIC, Reliable UDP via unsecure QUIC, and `zenoh-go` (SoftBank-sponsored CGo binding).
- [Zenoh 1.10.x: Mucalinda Release Blog (2026-08-18)](https://zenoh.io/blog/2026-08-17-zenoh-1.10/) — Waitable transport SHM provider (`ShmProviderState` `Wait`/`IntoFuture`, `z_obtain_shm_provider(blocking)`, `Session::obtain_shm_provider(bool blocking)`).
- [`eclipse-zenoh/zenoh` GitHub Releases (`1.9.x`–`1.10.2`)](https://github.com/eclipse-zenoh/zenoh/releases) — `1.10.2` (Oct 28, 2026) FreeBSD support (`#2087`), QUIC USO disable (`#2853`), codec/buffer bounds fixes (`#2594`–`#2606`), 3-round `unsafe` audit (`#2396`, `#2503`, `#2505`, `#2518`), and Rust `1.75` MSRV preservation (`#2828`, `#2837`).
