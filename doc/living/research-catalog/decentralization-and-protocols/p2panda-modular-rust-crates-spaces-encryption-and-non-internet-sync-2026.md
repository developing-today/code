# p2panda Modular Rust Stack: p2panda-spaces, p2panda-encryption, p2panda-auth & Multi-Transport Sync (Late 2026 Refresh)

- **Slug**: `p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026`
- **Category**: Local-First Protocols, Modular P2P & Group Encryption
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [p2panda-spaces, UniFFI & Offline Transport Evaluation for id Starter](./p2panda-spaces-uniffi-and-offline-transport-evaluation-for-id-starter.md)
  - [p2panda v0.6–v0.8 & v1-RC Modular Rust Crates (2026)](./p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**`p2panda`** has matured from a monolithic local-first daemon into a **10-crate modular Rust toolkit** (dual-licensed **MIT/Apache-2.0**, funded via EU Horizon 2020 / NLnet NGI programs `NGI-POINTER`, `NGI-ASSURE`, `NGI0-ENTRUST`, and `NGI0-COMMONS`) ([p2panda/p2panda](https://github.com/p2panda/p2panda), [OpenHaven p2panda Overview](https://openhaven.net/protocols/p2panda/)). Its core primitives separate CBOR-encoded Ed25519/BLAKE3 append-only logs (`p2panda-core`) from **iroh**/QUIC networking (`p2panda-net`), decentralized group permissions (`p2panda-auth`), and multi-device group encryption (`p2panda-spaces` + `p2panda-encryption` with **post-compromise security** and **optional forward secrecy**), while remaining CRDT-agnostic and explicitly engineered for **non-internet transports** including **packet radio, LoRa, and Bluetooth Low Energy (BLE)**.

## 2. Modular 10-Crate Architecture & FFI Surface

| Crate / Binding                         | Responsibility                                 | Key Properties                                                                                                      |
| --------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `p2panda`                               | High-level ergonomic umbrella API              | Composes lower-level crates for rapid app assembly                                                                  |
| `p2panda-core`                          | Append-only log entries & operation primitives | **CBOR**-encoded, **Ed25519**-signed, **BLAKE3**-hashed; transport-agnostic (internet, **packet radio, LoRa, BLE**) |
| `p2panda-net`                           | Data-type-agnostic P2P transport & gossip      | Built on **iroh** (QUIC/TLS) for NAT traversal and peer connectivity                                                |
| `p2panda-discovery`                     | Confidential topic & node discovery            | Privacy-preserving peer discovery without leaking plaintext topics                                                  |
| `p2panda-sync` & `p2panda-stream`       | Partial/incremental sync & stream processing   | Decouples log synchronization from application CRDT semantics                                                       |
| `p2panda-blobs` & `p2panda-store`       | Blob storage & pluggable persistence traits    | SQLite, in-memory, and filesystem storage backends                                                                  |
| `p2panda-spaces` & `p2panda-encryption` | Multi-device group data encryption             | Decentralized group encryption offering **post-compromise security** and **optional forward secrecy**               |
| `p2panda-auth`                          | Decentralized access control                   | Per-member group permissions without a central authority                                                            |
| `p2panda-ffi` & `p2panda-gobject`       | Experimental cross-language bindings           | **UniFFI** bindings targeting Node.js, Python, and Go; GLib/GObject bindings for Linux desktop apps                 |

## 3. Architectural Trade-Offs & Maturity Caveats

- **Pre-1.0 Alpha Stability**: The upstream repository explicitly flags `p2panda` as **Alpha**—breaking API changes are expected until `v1.0.0`, requiring pinned git/crate revisions and thin adapter boundaries ([p2panda/p2panda](https://github.com/p2panda/p2panda)).
- **CRDT-Agnostic & No Built-In Social Graph**: Unlike opinionated app frameworks, `p2panda` deliberately omits a built-in CRDT and social graph; applications pair it with Automerge, Loro, or custom state machines and supply their own identity/contact verification UX ([OpenHaven p2panda](https://openhaven.net/protocols/p2panda/)).
- **Forward Secrecy Optionality**: Allowing apps to toggle forward secrecy vs. long-lived history readability inside `p2panda-encryption` addresses the classic local-first tension where new devices or offline peers still need to decrypt historical logs while revoked peers must lose access to future edits (post-compromise security).

## 4. Cross-Platform, Android & Constrained-Link Implications

- **Android & Non-Rust Runtimes**: Experimental `p2panda-ffi` (**UniFFI**) unlocks Kotlin/Android, Python, Node.js, and Go consumption without re-implementing CBOR/Ed25519/encryption logic, while `p2panda-net` inherits Iroh's mobile QUIC NAT traversal.
- **Mesh / Off-Grid Readiness**: Compact CBOR + BLAKE3 + Ed25519 log framing in `p2panda-core` supports ultra-low-bandwidth links (**LoRa, packet radio, BLE**) where full IP/QUIC stacks cannot operate.

## 5. Concrete Relevance to `developing-today/code` (`id` & Mesh Networking)

- **Selective Crate Reuse in `id`**: Because `id` already invests in **Iroh** and **BLAKE3**, `p2panda-auth` and `p2panda-encryption`/`p2panda-spaces` are strong reference points (and potential drop-in experiments) for decentralized group permissions and multi-device E2EE alongside Keyhive and OpenMLS.
- **Off-Grid / BLE Extension Path**: `p2panda-core`'s transport-agnostic log framing provides a clean blueprint if `id` ever bridges local-first sync across BLE or LoRa mesh relays.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Dual MIT/Apache-2.0 license, Alpha / pre-`v1.0.0` status, NLnet/EU NGI grants (`NGI-POINTER`, `NGI-ASSURE`, `NGI0-ENTRUST`, `NGI0-COMMONS`), the 10 modular crates (`p2panda`, `p2panda-core`, `p2panda-net` over iroh, `p2panda-discovery`, `p2panda-sync`, `p2panda-blobs`, `p2panda-store`, `p2panda-stream`, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`), CBOR/Ed25519/BLAKE3 framing, packet radio/LoRa/BLE design target, post-compromise security + optional forward secrecy, and experimental `p2panda-gobject` / `p2panda-ffi` (UniFFI) bindings are verified directly from `github.com/p2panda/p2panda` and `openhaven.net/protocols/p2panda/`.
