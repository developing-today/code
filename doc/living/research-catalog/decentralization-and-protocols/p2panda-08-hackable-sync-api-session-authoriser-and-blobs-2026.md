# `p2panda` v0.8.0 (Nov–Dec 2026 Refresh): Hackable Sync API, Session Authoriser, `iroh` 1.4.1 & Android Field Lessons

- **Slug**: `p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026`
- **Category**: Local-First P2P Toolkits, Modular Rust Sync & Mobile Field Operations
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [`p2panda` 0.8 Session Authoriser & Android Doze Budget for `id` Starter](./p2panda-08-session-authoriser-and-android-doze-budget-for-id-starter.md)
  - [`p2panda` v0.6–v0.8 & v1-RC Modular Rust Crates](./p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md)
  - [NATS 2.15 JetStream Object Store vs. `iroh-blobs` 0.105.0 Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On **November 10, 2026**, **`p2panda` `v0.8.0`** landed a major modular-sync milestone across its 11-crate Rust workspace (`p2panda`, `p2panda-net`, `p2panda-discovery`, `p2panda-sync`, `p2panda-blobs`, `p2panda-core`, `p2panda-store`, `p2panda-stream`, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`), introducing a **Hackable Sync API**, a **Sync session authoriser** (with blocklist support in `p2panda-net`), an upgrade to **`iroh v1.4.1`** and **`iroh-gossip v0.102.0`** (`#1565`), a **`RUSTSEC-2026-0387`** fix in `p2panda-encryption`, and database transaction/connection-handling upgrades ([p2panda/p2panda GitHub](https://github.com/p2panda/p2panda), [p2panda v0.8.0 Release](https://newreleases.io/project/github/p2panda/p2panda/release/v0.8.0)). In December 2026, active commits unified a deterministic `Rng` abstraction from `p2panda-core` across discovery, net, encryption, spaces, store, and fuzzing targets. Despite this momentum, `p2panda` remains explicitly **pre-`v1.0.0`** with breaking API changes still expected, and independent 2026 Android production testing (`diaswarm`) surfaced critical mobile memory-retention and Doze-scheduling constraints ([alex-poor/diaswarm](https://github.com/alex-poor/diaswarm)).

## 2. Architecture & Crate Map (Late 2026)

| Crate / Binding                             | Responsibility                                                                           | Late-2026 Status                                                                                                                                                                                     |
| ------------------------------------------- | ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`p2panda-net`**                           | Data-type-agnostic P2P networking, discovery, gossip, and local-first sync               | Upgraded to `iroh v1.4.1` + `iroh-gossip v0.102.0` (`#1565`); added **Sync session authoriser** (blocklists); builds endpoints with `iroh`'s `Minimal` preset (no public DNS/DHT address publishing) |
| **`p2panda-sync`**                          | Local-first sync for append-only logs + traits for custom sync protocols                 | `v0.8.0` introduced the **Hackable Sync API** for custom application reconciliation                                                                                                                  |
| **`p2panda-blobs`**                         | Efficient transfer and storage of large files                                            | Dedicated blob crate alongside append-only log sync                                                                                                                                                  |
| **`p2panda-spaces` & `p2panda-encryption`** | Multi-device group encryption with post-compromise security and optional forward secrecy | `v0.8.0` patched **`RUSTSEC-2026-0387`**; deterministic `Rng` wiring landed Dec 2026 for fuzzing/simulation                                                                                          |
| **`p2panda-auth` & `p2panda-discovery`**    | Fine-grained per-member group permissions and confidential topic/node discovery          | Decoupled from transport; supports non-internet transports (BLE, LoRa, packet radio) via `p2panda-core`                                                                                              |
| **`p2panda-ffi` & `p2panda-gobject`**       | Experimental cross-language bindings (Node.js, Python, Go via **UniFFI**; GLib/GObject)  | Experimental; wraps the high-level `p2panda` API rather than low-level crate traits                                                                                                                  |

## 3. Real-World Android Field Lessons (`diaswarm`, 2026)

An independent open-source Android deployment (**`diaswarm`**, running `p2panda-net` over `iroh` + `p2panda-encryption` across phones) documented concrete operational limits relevant to mobile `id` deployments ([alex-poor/diaswarm](https://github.com/alex-poor/diaswarm)):

- **Privacy & Relay Metadata**: Because `p2panda` configures `iroh` with the `Minimal` preset, devices do not publish addresses to DNS or Mainline DHT; however, the default relay (`n0.iroh.link`, observed resolving to Hetzner Singapore `2a01:4ff:2f0::/48`) still observes node IDs, source IPs, and traffic cadence. Self-hosting a relay removes the third party but shrinks the anonymity set to one's own group.
- **Unbounded Log Storage**: Without application-level compaction/pruning, continuous mobile telemetry accumulated **~78 MB/year** per peer share.
- **Android Doze Background Sync**: Foreground/awake sync ran on a ~2-minute cadence, while Android Doze stretched background sync significantly unless exempted from battery optimization (no push wakeup channel).
- **Retained Memory Growth Leak**: Over a 3-hour Android phone soak test, live follower allocations roughly **doubled** due to retained objects—suspected to stem from `p2panda-net` re-creating per-topic broadcast channels for already-subscribed topics (plus a separate `iroh` leak worked around in a vendored patch).

## 4. Failure Modes & Trade-Offs

- **Pre-`1.0` API Churn**: The repository README explicitly flags that core data types and user-facing APIs are not yet stable for production until `v1.0.0`.
- **No Formal Cryptographic Audit**: While built on mainline RustCrypto/dalek primitives, `p2panda-encryption` and `p2panda-spaces` lack a completed public third-party audit as of late 2026.
- **Topic-Membership Visibility**: Even when payloads are ciphertext, gossip topic membership reveals which node IDs participate in a pool unless paired with `p2panda-discovery` confidential topic discovery and `v0.8.0` session-authoriser blocklists.

## 5. Concrete Relevance to `developing-today/code`

- **`id` Local-First & Offline Architecture**: `p2panda`'s `v0.8.0` **Sync session authoriser** and **Hackable Sync API** map cleanly onto `id`'s need to gate peer sync sessions by capability/blocklist before exchanging log ranges, while `p2panda-core`'s deterministic `Rng` enables reproducible simulation tests.
- **Android Guardrails**: Before adopting `p2panda-net` in an Android build, `id` must run a multi-hour mobile memory-soak benchmark checking per-topic broadcast channel reuse, budget for log pruning/compaction, and pair P2P sync with an explicit push/wakeup or WorkManager Doze policy.
- **Cross-Language / Roc / UniFFI**: `p2panda-ffi` demonstrates a clean UniFFI wrapper boundary, but until `v1.0.0` freezes traits, `id` should isolate `p2panda-*` crates behind an internal Rust facade crate.

## 6. Primary Citations

- [p2panda/p2panda Repository, Crate Map & README](https://github.com/p2panda/p2panda)
- [p2panda/p2panda v0.8.0 Release Notes (Nov 10, 2026)](https://newreleases.io/project/github/p2panda/p2panda/release/v0.8.0)
- [alex-poor/diaswarm — Real-World Android Field Report on `p2panda-net` + `iroh` + `p2panda-encryption`](https://github.com/alex-poor/diaswarm)
