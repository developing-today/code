# `p2panda 0.8.3` (Dec 2026): `p2panda-net` Erlang Supervision Trees, Unified `p2panda-core` `Rng`, FFI Reality & `Reflection v0.6.0` Pre-`1.0` Gate

> **Status**: Living Research Reference (`Lane 2 — Decentralization & Protocols`)
> **Verified**: 2026-12-24
> **Primary Targets**: `id`, `fleet`, `super`, `launchpad` (fault-tolerant P2P actor supervision over `iroh`, deterministic fuzzing/RNG injection, FFI packaging boundaries, and pre-`1.0` wire-migration risk)
> **Related Catalog Entries**:
>
> - [`p2panda 0.8`: Hackable Sync API, Session Authoriser & Blobs (2026)](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md)
> - [`p2panda 0.8` Session Authoriser & Android Doze Budget for `id` (Starter)](./p2panda-08-session-authoriser-and-android-doze-budget-for-id-starter.md)
> - [`p2panda` Discovery Confidential Topics & `p2panda-blobs` (2026)](./p2panda-discovery-confidential-topics-and-p2panda-blobs-2026.md)
> - [`p2panda` Modular Rust Crates: Spaces, Encryption & Non-Internet Sync (2026)](./p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026.md)
> - [`p2panda v0.6` to `v0.8` and `v1` RC (2025–2026): Modular Rust Crates & Archiving `aquadoggo`](./p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md)

## Executive Summary

As of late December 2026, the [`p2panda/p2panda`](https://github.com/p2panda/p2panda) Rust workspace (`p2panda-blobs v0.8.3`, `p2panda-net ^0.8.1`, `p2panda-spaces ^0.8.1`) demonstrates a mature, transport-modular local-first networking stack layered over `iroh`—yet remains explicitly **pre-`1.0.0`** with active breaking changes across wire formats and core traits ([GitHub `p2panda/p2panda`](https://github.com/p2panda/p2panda); [docs.rs `p2panda`](https://docs.rs/p2panda)).

Four late-2026 engineering signals stand out for `developing-today/code`:

1. **Erlang-Inspired Supervision Trees in `p2panda-net`**: Every `p2panda-net` subsystem (iroh `Endpoint`, Confidential Topic Discovery, Gossip, `LogSync`, `MdnsDiscovery`, `AddressBook`) is built on an internal **Actor Model** that can be monitored and automatically restarted on critical panics/failures via the `supervisor` feature flag ([docs.rs `p2panda-net`](https://docs.rs/p2panda-net)).
2. **Workspace-Wide `p2panda-core` `Rng` Unification (Dec 2026)**: Recent December 2026 commits standardized a single `Rng` implementing `rand` traits in `p2panda-core` and propagated it across `p2panda-discovery`, `p2panda-encryption`, `p2panda-net`, `p2panda-spaces`, `p2panda-store`, `fuzz`, and `p2panda` (including `from_rng` credential generation) to enable deterministic testing and fuzzing across the entire stack ([GitHub `p2panda/p2panda`](https://github.com/p2panda/p2panda)).
3. **FFI Maturity Gap (`p2panda-gobject` vs. `p2panda-ffi`)**: While the project lists both `p2panda-gobject` (introspectable GLib/GObject bindings) and `p2panda-ffi` (UniFFI for Node.js, Python, Go), maintainers confirmed that `p2panda-ffi` is unpublished and substantially behind `p2panda-gobject`, particularly for Go (`uniffi-bindgen-go`) ([p2panda Mastodon status](https://autonomous.zone/@p2panda/116444947237876945)).
4. **Real-World Validation & Migration Gate from `p2panda/reflection` (`v0.6.0`, Dec 2026)**: Modal Collective's daily-driver local-first GTK editor [`p2panda/reflection`](https://github.com/p2panda/reflection) (preparing `v0.6.0` on GNOME 51 via Flathub Beta `cx.modal.Reflection`) reported almost zero networking/sync failures over `iroh` + `p2panda-net` even on tricky networks—yet explicitly **defers Reflection `1.0`** until `p2panda 1.0.0` stabilizes because message-format changes still break compatibility with persisted user data ([Reflection Spring Update](https://modal.cx/blog/reflection-spring-update/); [Modal Reflection](https://modal.cx/reflection)).

## 1. `p2panda-net` Actor Supervision & Privacy Architecture

[`p2panda-net`](https://docs.rs/p2panda-net) models local-first event delivery as a data-type-agnostic broadcast layer (bringing your own JSON/CBOR/CRDT payload and choosing a Base Convergent Data Type such as `LogSync` append-only logs, transitioning to live gossip push once initial sync finishes):

| Module / Feature                        | Responsibility                                                                                                                                                                    | Privacy / Fault-Tolerance Guarantee                                                                                                                        |
| :-------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`iroh` `Endpoint`**                   | Direct Internet P2P connections using QUIC, self-certified TLS 1.3, QUIC Address Discovery (QAD / STUN), and TURN relay fallbacks (with future BLE/LoRa mesh transports planned). | Caller retains full control over bootstrap/STUN/TURN/relay servers or direct intermediary-free connections.                                                |
| **Confidential Topic Discovery & Sync** | Finds peers and exchanges application data scoped to shared topics.                                                                                                               | Only reveals node/topic metadata to peers that already possess knowledge of the same topic.                                                                |
| **`MdnsDiscovery`**                     | Discovers nearby devices on the local network.                                                                                                                                    | **Disabled by default** to prevent accidental metadata leakage on untrusted LANs.                                                                          |
| **Network Identifiers**                 | Partitions overlays at the network boundary.                                                                                                                                      | **Known Privacy Caveat (`#965`)**: The network identifier itself is **not yet secret** on the wire ([docs.rs `p2panda-net`](https://docs.rs/p2panda-net)). |
| **`Supervisor` (`supervisor` feature)** | Erlang-inspired supervision tree over internal Actor-model modules.                                                                                                               | Monitors actors and automatically restarts subsystems on critical failures caused by internal bugs or third-party dependency panics.                       |

## 2. December 2026 Workspace State & Production Evidence

| Signal                           | Verified Dec 2026 State                                                                                                                                                                                                                                           | Source                                                                                                                                            |
| :------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Crate Versions**               | `p2panda-blobs v0.8.3`, `p2panda-net ^0.8.1`, `p2panda-spaces ^0.8.1` (workspace also contains `p2panda-core`, `p2panda-auth`, `p2panda-discovery`, `p2panda-encryption`, `p2panda-store`, `p2panda-stream`, `p2panda-sync`, `p2panda`).                          | [GitHub `p2panda/p2panda`](https://github.com/p2panda/p2panda), [docs.rs `p2panda`](https://docs.rs/p2panda)                                      |
| **Unified `Rng` Refactor**       | `p2panda-core` defines `Rng` implementing `rand` traits; propagated across `discovery`, `encryption`, `net`, `spaces`, `store`, `fuzz`, and `p2panda` (`from_rng` for credentials).                                                                               | [GitHub `p2panda/p2panda`](https://github.com/p2panda/p2panda)                                                                                    |
| **Reference App (`Reflection`)** | `p2panda/reflection` preparing `v0.6.0` (Dec 24, 2026; GNOME 51, GPL-3.0; Flathub Beta + macOS `.dmg`). Network sync over `iroh` + `p2panda-net` reported as highly reliable in daily use, but stable `1.0` is blocked on `p2panda 1.0.0` wire/storage stability. | [GitHub `p2panda/reflection`](https://github.com/p2panda/reflection), [Reflection Spring Update](https://modal.cx/blog/reflection-spring-update/) |
| **Non-Rust Bindings**            | `p2panda-gobject` (GLib/GObject) is the more advanced path; `p2panda-ffi` (UniFFI for Node.js, Python, Go) remains experimental/unpublished.                                                                                                                      | [p2panda Mastodon](https://autonomous.zone/@p2panda/116444947237876945), [GitHub `p2panda/p2panda`](https://github.com/p2panda/p2panda)           |

## 3. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super`, `launchpad`)

1. **Adopt `p2panda-net`'s Supervision-Tree & Privacy Defaults in `id-sync`**:
   - **Actor Supervision**: Modeling `id-sync` subsystems (discovery, gossip, log/blob sync, relay transport) as supervised actors that restart cleanly on subsystem faults prevents a single malformed peer frame or third-party panic from taking down the entire `id` daemon.
   - **mDNS Off-by-Default + Secret Network IDs**: Mirror `p2panda-net`'s default-off mDNS posture on untrusted LANs, and track `#965` so `id` never treats plaintext network identifiers as confidential secrets.
2. **Propagate a Unified `Rng` Trait Across `id-*` Crates & Fuzzers**: `p2panda`'s Dec 2026 `p2panda-core::Rng` refactor (flowing all the way into `from_rng` credential generation and `fuzz/`) is a clean blueprint for deterministic property testing (`proptest`) and reproducible sync-protocol fuzzing in `pkgs/id/crates/id-sync`.
3. **Hold `p2panda` Out of Durable Production Storage Until `v1.0.0` Ships**: Reflection's experience is an unmistakable production signal—even `p2panda`'s own authors refuse to promise long-term data migrations before `p2panda 1.0.0`. For `id`, keep `iroh` directly as our transport layer and treat `p2panda-spaces` / `p2panda-net` as architectural references (or isolated prototype targets) until wire and storage formats freeze at `1.0.0`.
4. **Do Not Depend on `p2panda-ffi` for Android/Go/JS Clients**: Because `p2panda-ffi` lags `p2panda-gobject` and remains unpublished, any cross-language `id` client (Android/Kotlin, Web/Wasm) should continue using our own UniFFI/C-ABI boundary over `id-*` crates rather than betting on upstream `p2panda-ffi`.

## 4. Verification & Sources

- [GitHub — `p2panda/p2panda` Workspace (`v0.8.3` / Dec 2026 `p2panda-core` `Rng` refactor)](https://github.com/p2panda/p2panda)
- [docs.rs — `p2panda-net` (Actor Supervision Trees, `iroh`, Confidential Discovery, `#965`)](https://docs.rs/p2panda-net)
- [docs.rs — `p2panda` (`p2panda-net ^0.8.1`, `p2panda-spaces ^0.8.1`)](https://docs.rs/p2panda)
- [GitHub — `p2panda/reflection` (`v0.6.0`, GNOME 51, GPL-3.0)](https://github.com/p2panda/reflection)
- [Modal Collective — Reflection Spring Update (Apr 22, 2026)](https://modal.cx/blog/reflection-spring-update/)
- [Modal Collective — Reflection Overview (`p2panda 1.0` migration gate)](https://modal.cx/reflection)
- [p2panda Mastodon — `p2panda-ffi` vs. `p2panda-gobject` Status (Apr 21, 2026)](https://autonomous.zone/@p2panda/116444947237876945)
