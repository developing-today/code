---
slug: automerge-keyhive-beekem-and-subduction-evaluation-for-id
title: "Evaluating Automerge 3 + Keyhive (BeeKEM/Keyline) + Subduction for id Local-First Collaboration"
category: protocols-and-sync
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - automerge-3-and-repo-3-alpha-nov-2026-subduction-sedimentree-keyhive-beekem-and-author-masking-2026.md
  - p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md
  - ../decentralization-and-protocols/ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md
  - ../decentralization-and-protocols/keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md
  - ../decentralization-and-protocols/iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md
---

# Evaluating `Automerge 3` + `Keyhive` (`BeeKEM`/`Keyline`) + `Subduction` for `id` Local-First Collaboration

## Executive Summary

Combining `Automerge 3.0`, `automerge-repo v3.0-alpha` (`Subduction` + `Sedimentree`), and `Keyhive` (`BeeKEM` Continuous Group Key Agreement + `Keyline` authority graph + `keyhive_content` causal encryption) is architecturally the strongest open-source local-first encrypted collaboration stack on the horizon for `id`, **but it is not yet production-ready as of December 2026**. `Subduction` ships with a native `subduction_iroh` QUIC transport crate and NixOS/Home Manager flake modules that align cleanly with `id`'s `Iroh 1.0` + Nix architecture, yet upstream explicitly warns against production deployment ("early preview / DO NOT use for production use cases"), `subduction_keyhive` still lags on `keyhive_core v0.7.0` behind `keyhive_core v0.10.0` (issue `#323`), and `Keyhive` remains classical-only (X25519 + Ed25519) and un-audited.

**Recommendation for `id`**: Adopt `Automerge 3.0` + `Sedimentree` storage/wire abstractions behind an internal trait boundary in a non-critical experimental feature flag, prototype `subduction_iroh` against `id`'s self-hosted Iroh relay mesh, and **defer production encryption migration to `Keyhive`** until `subduction_keyhive` catches up to `keyhive_core v0.10.0+`, the canonical codec stabilizes, and an external cryptographic audit completes.

---

## Architecture, Protocol Layers & State Model

The evaluated stack separates CRDT state, content-addressed delta synchronization, transport framing, and decentralized group authorization into four composable Rust-first layers:

| Layer                    | Crate / Package                                                                                             | Primary Responsibility                                                     | State & Wire Model                                                             |
| :----------------------- | :---------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **CRDT Engine**          | `Automerge 3.0`                                                                                             | Conflict-free JSON/text document state & `Automerge.maskAuthor` privacy    | Columnar compressed change graphs; author actor IDs masked before share        |
| **Storage & Strata**     | `sedimentree_core`, `sedimentree_fs_storage`                                                                | Probabilistic depth-stratified commit tree (leading-zero-byte hash strata) | 32-byte doc IDs; loose commits + async compaction; single-read parallel loads  |
| **Sync & Transport**     | `subduction_core`, `subduction_iroh`, `subduction_websocket`, `subduction_http_longpoll`, `subduction_wasm` | Stateful/stateless delta sync over pluggable transports + relay fan-out    | Multiplexed stream sync; `pushwork@3.0.0-sk.0` relay-only sync server          |
| **Authorization & E2EE** | `keyhive_core v0.10.0` (`@keyhive/keyhive v0.6.0`), `keyhive_content`                                       | `BeeKEM` CGKA, `Keyline` capability graph, causal encryption               | Classical X25519 + Ed25519; custom canonical codec replacing `bincode`/`serde` |

### Key Question 1: Transport Binding (`Subduction` over `Iroh 1.0` QUIC vs. `WebTransport` Relays)

1. **Native `subduction_iroh` Binding (Preferred for Native `id` & Fleet Peers)**:
   - The `inkandswitch/subduction` workspace includes a first-party `subduction_iroh` crate built directly on Iroh QUIC endpoints, avoiding a custom framing bridge between `Subduction` and `id`'s [Iroh 1.0 self-hosted relay mesh](../decentralization-and-protocols/iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md).
   - Direct QUIC hole-punching reduces median sync latency on LAN/peer-to-peer links and eliminates head-of-line blocking across concurrent document sync streams, while falling back transparently to Iroh DERP/HTTPS relays when symmetric NATs block UDP.
   - `Subduction` also ships `subduction_tokio`, `subduction_cli`, and NixOS / Home Manager flake modules, enabling an always-on `id` sync peer or `pushwork`-style blind relay to be deployed declaratively on Fleet nodes.
2. **Browser / Wasm Fallback (`subduction_websocket`, `subduction_http_longpoll`, `WebTransport`)**:
   - Browsers cannot open raw UDP sockets for Iroh hole-punching. For `id`'s web/Wasm clients (`subduction_wasm` + `automerge_subduction_wasm`), `subduction_websocket` (and `subduction_http_longpoll` for restrictive corporate proxies) provides the immediate compatible transport, with `WebTransport` relays serving as the future multiplexed QUIC-in-browser upgrade path once browser `WebTransport` parity and `Subduction` transport adapters mature.
   - **Relay Semantics Constraint**: Recent `Subduction` fixes (`#334`, `#348`) highlight two operational edge cases for relay nodes: relays must wait for upstream fetch completion before declaring sync convergence (`#334`), and strict wire-size limits must return explicit wire-limit errors (`#348`) rather than dropping connections silently during large initial document hydrations.

### Key Question 2: Revocation, Key Rotation (`BeeKEM`) & Canonical Codec Overhead

1. **`Keyline` Authority Graph & Causal Encryption (`keyhive_core v0.10.0`)**:
   - In `@keyhive/keyhive v0.6.0` / `keyhive_core v0.10.0`, Keyhive replaced the earlier ad-hoc permission model with the **Keyline** authority graph and **`keyhive_content`** causal encryption, while removing the footgun "World Public" visibility mode in favor of explicit app-scoped public patterns.
   - **Concurrent Member Removal (`BeeKEM`)**: `BeeKEM` adapts MLS TreeKEM to local-first, partition-tolerant graphs where two admins may concurrently revoke members or rotate keys while offline. Instead of requiring a linear delivery service (like standard MLS), `BeeKEM` resolves concurrent tree updates into a deterministic conflict-free key state once partitions heal, at the cost of holding multiple concurrent epoch keys until causal convergence.
2. **Canonical Codec vs. `bincode`/`serde` on Mobile & Wasm**:
   - `keyhive_core v0.10.0` replaced `bincode`/`serde` serialization with a custom **canonical codec** so cryptographic signatures and content hashes are deterministic across Rust native (`x86_64`/`arm64`) and `wasm32` targets without serializer drift.
   - Because `subduction_keyhive` currently lags on `keyhive_core v0.7.0` (`#323`), end-to-end encrypted `Subduction` sync cannot yet exercise the `v0.10.0` canonical codec or `Keyline` graph without maintaining an out-of-tree fork.

---

## History, Evolution & Ecosystem Trajectory

- **Automerge 1–2 → Automerge 3 (`automerge-repo v3.0.0-alpha.1`)**: Earlier `automerge-repo` versions coupled document storage to full-history chunk lists and stateful bloom-filter sync handshakes that scaled poorly with thousands of small documents or blind relays. `automerge-repo v3.0.0-alpha.1` (November 2026) rebuilds the storage and sync engine on `Sedimentree` + `Subduction`, introducing 32-byte document IDs, loose commit writes with deferred compaction, single-read parallel document loads, `Repo.query()`, `DocHandle.hasHeads`, and `Automerge.maskAuthor` for metadata minimization.
- **Keyhive `v0.5` → `v0.6` (`keyhive_core v0.10.0`)**: Transitioned from research prototype to a deterministic wire codec, causal content encryption (`keyhive_content`), and `Keyline` capability delegation.
- **Comparison with `p2panda`**: As analyzed in [p2panda Modular Rust P2P Stack 2026](p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md), `p2panda` also pairs Iroh endpoints with log-sync and group encryption; `Automerge 3 + Subduction + Keyhive` has stronger rich-text/JSON CRDT ergonomics, whereas `p2panda` currently exhibits tighter end-to-end integration across its transport and encryption crates.

---

## Trade-Offs, Failure Modes & Benchmarks

| Dimension                   | Strengths                                                                                                    | Failure Modes & Operational Risks                                                                                                      |
| :-------------------------- | :----------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------- |
| **Sedimentree Compaction**  | Loose commits keep write latency low; depth-based leading-zero-byte strata allow O(log N) set reconciliation | Boundary-condition bugs in stratum splitting (`#325`, `#326`); uncompacted loose-commit growth increases initial hydration round trips |
| **BeeKEM Revocation**       | Partition-tolerant concurrent revocation without a central MLS Delivery Service                              | Post-compromise security (PCS) degrades during prolonged network partitions; multi-epoch key retention increases memory/CPU on mobile  |
| **Cryptography Posture**    | Deterministic canonical codec prevents cross-platform signature verification failures                        | Classical-only (X25519 + Ed25519); no post-quantum KEM hybrid yet; un-audited pre-alpha status                                         |
| **Wasm / Mobile Footprint** | `subduction_wasm` + `automerge_subduction_wasm` share core Rust logic                                        | Rust `>= 1.91` toolchain requirement; large combined Wasm bundle size when bundling Automerge + Keyhive + Subduction together          |
| **Relay Fan-Out**           | `pushwork@3.0.0-sk.0` enables untrusted blind relays                                                         | Relay upstream-fetch races (`#334`) and wire-limit truncation (`#348`) can stall cold-start sync if unmonitored                        |

---

## Cross-Platform, Wasm & Android Implications

- **Rust Toolchain Floor**: `inkandswitch/subduction` requires **Rust `>= 1.91`**, which must be pinned in `developing-today/code`'s Nix flake before enabling workspace integration.
- **Wasm (`wasm32-unknown-unknown`)**: `automerge_subduction_wasm` and `@keyhive/keyhive` compile to Wasm, but running `BeeKEM` key tree updates synchronously on the browser main thread risks frame drops on low-end mobile devices; run Keyhive/Subduction inside a Dedicated Web Worker with IndexedDB-backed `Sedimentree` persistence.
- **Android (`arm64-v8a`)**: Embedding `subduction_iroh` + `keyhive_core` inside a Rust `cdylib` requires Android `16 KB` ELF page-size alignment (`NDK r28+` / `-Wl,-z,max-page-size=16384`) and careful battery/Doze lifecycle management so background QUIC keep-alives do not drain mobile batteries.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Source Code)

- `inkandswitch/subduction` is a MIT/Apache-2.0 Rust workspace (`Rust >= 1.91`) containing `sedimentree_core`, `sedimentree_fs_storage`, `subduction_crypto`, `subduction_core`, `subduction_iroh`, `subduction_websocket`, `subduction_hyper`, `subduction_http_longpoll`, `subduction_tokio`, `subduction_wasm`, `automerge_subduction_wasm`, and `subduction_cli`, plus NixOS/Home Manager flake modules, with an explicit warning not to use it in production yet ([Subduction GitHub](https://github.com/inkandswitch/subduction)).
- `automerge-repo v3.0.0-alpha.1` (Nov 2026) adopts Sedimentree/Subduction with 32-byte doc IDs, loose commits + later compaction, single-read parallel loads, `Repo.query()`, `DocHandle.hasHeads`, and `Automerge.maskAuthor` ([Automerge Blog — Nov 2026](https://automerge.org/blog/2026-november/)).
- `@keyhive/keyhive v0.6.0` / `keyhive_core v0.10.0` introduces `Keyline`, `keyhive_content` causal encryption, and a custom canonical codec replacing `bincode`/`serde`, removing "World Public"; `subduction_keyhive` currently lags on `keyhive_core v0.7.0` (`#323`) ([Automerge Blog — Nov 2026](https://automerge.org/blog/2026-november/)).
- `Keyhive` uses classical X25519 (`BeeKEM`) + Ed25519 (no post-quantum hybrid), is Apache-2.0 licensed, and is pre-alpha / un-audited ([Evolu Comparison](https://www.evolu.dev/docs/comparison)).

### Vendor Claims (Project Authors' Roadmap & Performance Framing)

- Automerge authors report that Sedimentree loose commits plus deferred compaction and single-read parallel loads substantially reduce cold-start and incremental sync overhead compared to `automerge-repo v2` ([Automerge Blog — Nov 2026](https://automerge.org/blog/2026-november/)).
- Authors position `pushwork@3.0.0-sk.0` as a viable relay-only blind sync server pattern for multi-device collaboration.

### Speculation & Open Engineering Questions

- **Wasm/Mobile `BeeKEM` Latency**: Independent, reproducible benchmarks of `keyhive_core v0.10.0` concurrent 50-member revocations on mid-range Android `arm64` and Safari Wasm have not yet been published; latency budgets for `id` mobile workspaces remain to be measured in-repo.
- **`subduction_keyhive` Convergence Timeline**: Whether `subduction_keyhive` upgrades cleanly to `keyhive_core v0.10.0+` without breaking wire compatibility with `automerge-repo v3.0.0-alpha.1` is unconfirmed until `#323` lands.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Primary Consumer)**: Directly informs `id`'s multi-device encrypted workspace sync layer. Prototype `subduction_iroh` + `sedimentree_fs_storage` behind `id`'s storage/sync trait, use `Automerge.maskAuthor` for privacy-preserving document sharing, and hold production E2EE cutover until `subduction_keyhive` tracks `keyhive_core v0.10.0+` and completes an audit.
- **Fleet**: Can host declarative NixOS `subduction` / `pushwork`-style blind relays alongside `id`'s always-on Iroh mesh peers using upstream's NixOS flake modules.
- **Super & Launchpad**: Launchpad's collaborative notebooks/manifests and Super's shared workspace metadata can reuse `id`'s `Sedimentree` sync adapter without re-implementing CRDT replication, while keeping Web/Wasm clients on `subduction_websocket` until `WebTransport` matures.
- **Roc**: No direct runtime dependency; Roc apps targeting `id` workspaces interact through host-provided document/sync effects rather than linking `Subduction` directly.

---

## Bidirectional Cross-Links

- [Automerge 3 & automerge-repo 3 Alpha (Nov 2026): Subduction, Sedimentree, Keyhive BeeKEM & Author Masking](automerge-3-and-repo-3-alpha-nov-2026-subduction-sedimentree-keyhive-beekem-and-author-masking-2026.md)
- [p2panda Modular Rust P2P Stack 2026: Iroh Endpoint, LogSync, Confidential Discovery & Group Encryption](p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md)
- [Ink & Switch: BeeKEM, Keyhive & LivelyMerge Local-First Architecture (2026)](../decentralization-and-protocols/ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
- [Keyhive 0.6: Keyline, Causal Encryption, Canonical Codec, App-Public Pattern & BeeKEM Benchmarks (2026)](../decentralization-and-protocols/keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
- [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](../decentralization-and-protocols/iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)

## Primary Citations

- [Automerge Blog — November '26 (`automerge-repo v3.0.0-alpha.1`, `Keyhive v0.6.0`, `Subduction`)](https://automerge.org/blog/2026-november/)
- [Ink & Switch — `subduction` GitHub Repository (Rust workspace, `subduction_iroh`, `sedimentree_core`, Nix modules)](https://github.com/inkandswitch/subduction)
- [Evolu — Local-First Architecture & Cryptography Comparison (`Keyhive` X25519/Ed25519, pre-alpha posture)](https://www.evolu.dev/docs/comparison)
