# `p2panda` (`v0.6.0` → `v0.8.x` → `v1.0.0-rc`, `2025`–`2026`): Archiving `aquadoggo`, Modular Rust Crates & Local-First Trade-Offs vs. Iroh / Willow

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Matrix `vodozemac` vs. OpenMLS & `p2panda-encryption` for `id`](./matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (3D RBSR)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [Iroh `1.0` & `iroh-blobs` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Starter: `p2panda 0.8` Encryption & Modular Sync vs. Iroh/Willow for `id`](./starter-p2panda-08-encryption-and-modular-sync-vs-iroh-willow-for-id-2026.md)

## 1. Executive Summary

Between 2025 and 2026, **`p2panda`** completed a major architectural pivot from its legacy monolithic node (`aquadoggo` + GraphQL + `shirokuma` + `tauri-example`, officially archived on December 25, 2025 per [`p2panda/tauri-example`](https://github.com/p2panda/tauri-example)) into a clean, composable suite of Rust crates (`v0.6.0` → **`v0.8.x`**, advancing toward a **`v1.0.0` release candidate** in 2026 per [`@p2panda` announcement](https://autonomous.zone/@p2panda/116296879897992594) and [newreleases.io](https://newreleases.io/latest?start=brwk8cg)). Instead of forcing an opinionated GraphQL daemon and AGPL-3.0 stack, the modular `0.8.x` crates let Rust applications pick only the primitives they need: append-only signed logs (`p2panda-core`), storage (`p2panda-store`), stream processing (`p2panda-stream`), data-type-agnostic P2P networking/gossip (`p2panda-net`), and decentralized group encryption (`p2panda-encryption`).

## 2. Modular Crate Architecture (`0.8.x`)

Verified from [Lib.rs Cryptography](https://lib.rs/cryptography), [Lib.rs Network Programming](https://lib.rs/network-programming?sort=popular.atom), and [Docs.rs `p2panda-stream 0.8.1`](https://docs.rs/crate/p2panda-stream/latest):

- **`p2panda-core ^0.8.1` & `p2panda-store ^0.8.1`**: Cryptographically signed, Ed25519-authenticated append-only operations and hash-chained logs decoupled from any fixed schema or query engine.
- **`p2panda-stream 0.8.1`**: Composable async stream combinators for ingesting, validating, ordering, and pruning replicated operations (`0.4.0` Jul 2025 → `0.5.0` Jan 2026 → `0.8.1` 2026).
- **`p2panda-net`**: Data-type-agnostic P2P networking, peer discovery, gossip, and local-network sync (built to pair cleanly with modern QUIC/Iroh transports rather than reinventing NAT traversal from scratch).
- **`p2panda-encryption v0.8.3`**: Decentralized group data- and message-encryption crate delivering **post-compromise security (PCS)** and optional **forward secrecy (FS)** without requiring a central MLS Delivery Service—tailored specifically for offline-first, eventually consistent P2P groups where peers go offline for weeks.

## 3. Trade-Offs vs. Iroh & Willow

| Dimension              | `p2panda 0.8.x`                                                                 | `iroh 1.0`                                                               | `Willow` / `Meadowcap`                                                                                            |
| :--------------------- | :------------------------------------------------------------------------------ | :----------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- |
| **Core Abstraction**   | Modular Rust crates for signed logs, gossip, and decentralized group E2EE       | QUIC P2P transport, relays, `iroh-blobs` (BLAKE3/`bao-tree`), `irpc`     | 3D range-based set reconciliation (`namespace`, `subspace`, `path` + `time`) + capability tokens                  |
| **Group E2EE Story**   | First-class (`p2panda-encryption v0.8.3`: PCS + optional FS for offline groups) | Transport-layer TLS/QUIC (application brings its own at-rest group E2EE) | Specification-level capability scoping; payload encryption is application-defined                                 |
| **Ecosystem Maturity** | Rapidly stabilizing toward `v1.0.0-rc`; legacy `aquadoggo` archived             | Production Rust transport/blob stack (`1.0` line)                        | Detailed specs (`willow25`), WIP reference implementations ([OpenHaven](https://openhaven.net/protocols/willow/)) |

## 4. Failure Modes & Operational Considerations

- **Legacy Docs & Examples Trap**: Tutorials referencing `aquadoggo`, `fishy`, `shirokuma`, or `p2panda/tauri-example` (archived Dec 25, 2025) target the deprecated pre-modular architecture—new Rust integrations should depend strictly on the `0.8.x`+ modular crates.
- **Forward Secrecy vs. Late-Joining History**: In `p2panda-encryption`, enabling strict forward secrecy prevents newly added group members from decrypting historical log entries; pick data-encryption mode (PCS without historical FS) when syncing shared notebooks/workspaces where late joiners need history.

## 5. Concrete Relevance to `developing-today/code`

- **Composable `id` Stack**: `p2panda-encryption v0.8.3` fills the exact gap between `iroh` (authenticated QUIC transport + `iroh-blobs` verified streaming) and `yrs` / `Loro` (CRDT payloads)—providing audited, offline-tolerant group E2EE with post-compromise security without operating a central Matrix/MLS server.
