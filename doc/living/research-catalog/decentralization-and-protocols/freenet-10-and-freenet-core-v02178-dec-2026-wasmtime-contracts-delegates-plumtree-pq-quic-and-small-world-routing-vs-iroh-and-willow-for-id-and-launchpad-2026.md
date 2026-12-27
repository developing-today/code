# Freenet 1.0 & `freenet-core v0.2.178` (Dec 2026): Wasmtime Contracts & Delegates, Join-Semilattice Summary/Delta Sync, Plumtree + BLAKE3 IHAVE, Post-Quantum QUIC, and Small-World Routing vs. Iroh & Willow for `id` and Launchpad

- **Category**: Decentralization & Protocols — P2P Application Platforms, WebAssembly State Machines, Join-Semilattice Sync, Small-World Routing, Post-Quantum Transport
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: `id`, `Launchpad`, `Super`, `Fleet`, `ROC Arcade`, Research Library (`#20785`)
- **Primary Upstream**: [Freenet 1.0 Announcement (Dec 25, 2026)](https://freenet.org/about/news/freenet-1-0/), [Freenet Whitepaper (Nov 9, 2026)](https://freenet.org/whitepaper/), [`freenet/freenet-core` Releases (`v0.2.169`–`v0.2.178`, Dec 2026)](https://github.com/freenet/freenet-core/releases) (MIT / Apache-2.0)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Relevance to `id`, Launchpad, and ROC Arcade

On **December 25, 2026**, Ian Clarke and The Freenet Project, Inc. (501(c)(3) nonprofit; MIT/Apache-2.0 core) announced **Freenet 1.0**—a protocol-compatibility milestone for the Rust-based decentralized application platform formerly codenamed Locutus (distinct from the original anonymity network, now renamed [Hyphanet](https://en.wikipedia.org/wiki/Hyphanet)). Importantly, the **"1.0" declaration is a backward-compatibility commitment for deployed WebAssembly contracts and delegates rather than a feature-complete binary tag**: the live reference runtime on GitHub is **`freenet-core v0.2.178`** (with `freenet-stdlib 0.12.4`, MSRV Rust `1.95`, and daily rehearsals for the binary `1.0.0` bump via `#6483`/`#6655`).

For `developing-today/code`, Freenet `1.0` / `v0.2.178` is one of the closest production case studies in late 2026 of a **server-free, token-free, Rust + Wasmtime P2P application runtime** operating on a live public network (~443 active peers in the May 2026 whitepaper snapshot; >180 apps indexed on Atlas including [River](https://lib.rs/crates/river-core) `0.7.0`, `Fora`, `FreeChess`, `VoxRedux`, `FreePlace`, `FreeHole`, `clover-search`, and `freenet-git`). Its December 2026 hardening series (`v0.2.169`–`v0.2.178`) reveals concrete engineering patterns—and sharp failure modes—directly relevant to `id`, Launchpad, and ROC Arcade:

1. **Contracts vs. Delegates cleanly split public CRDT/semilattice state from device-local secrets**: Contracts are Wasm modules defining application-specific join-semilattices replicated across ring peers, while delegates are local-only Wasm modules holding signing keys and private state (never leaving the node).
2. **Real-world P2P broadcast storms require Plumtree + BLAKE3 IHAVE + per-contract budgets**: Facing a `4.32 GB/day/node` bandwidth baseline (`#5153`), `freenet-core` shipped Plumtree eager/lazy tree pruning (`#6471`), `8 KiB` `OfferState` IHAVE with `O(1)` BLAKE3 caching (`#6459`), code-hash-first GET/PUT (`#6468`), wire `zstd` (`#6455`), and a default `1 MB/s` upload cap (`#6520`).
3. **Wasmtime sandboxing needs out-of-process compilation & self-loop guards**: `v0.2.174`–`v0.2.178` upgraded to **`wasmtime 48.0.11`** (`#6689`), moved contract compilation into a bounded worker process (`#6681`), enforced fair per-tier contract loop scheduling (`#6687`), and exposed a subtle **delegate self-write oscillation bug** (`#5558`) when non-byte-stable recomputations re-trigger notifications.
4. **Post-quantum transport and release signing are already live in `v0.2.172`+**: Hybrid **`X25519MLKEM768`** QUIC key exchange (`#6576`) and dual **`Ed25519 + ML-DSA-87`** auto-updater signatures (`#6578`) mirror the post-quantum trajectory of Iroh `1.5`–`1.7` and NATS `2.15`.
5. **Known gaps disqualify Freenet as a drop-in replacement for Iroh/Willow in `id` today**: Cross-device delegate synchronization is unimplemented (manual encrypted export/import only), multi-tens-of-MB contracts suffer GET `NotFound` and late-update issues (`#6606`, `#6695`), and Sybil-resistant peer identity / network-level abuse resistance remain open research problems.

## 2. Architecture: Contracts, Delegates & Small-World Ring Routing

Primary source: [Freenet Whitepaper (Nov 9, 2026)](https://freenet.org/whitepaper/) ([PDF](https://freenet.org/pdf/freenet-whitepaper.pdf)) and [`freenet/freenet-core` Releases](https://github.com/freenet/freenet-core/releases).

### 2.1 Core Primitives

- **Contracts (Replicated Public State)**: A contract is a compiled WebAssembly module paired with immutable parameters; its cryptographic key is derived from the Wasm bytecode plus parameters. Contract state is public and replicated across peers near the contract's location on the routing ring. Even web frontends (`web-container-contract`) are ordinary contract state carrying a MIME type—with `v0.2.172` (`#6557`) raising web archive limits from `4,096` to **`16,384` files/folders** and raising web-container metadata to `64 KB` (`#6569`) to fit post-quantum signatures.
- **Delegates (Local-Only Private State)**: A delegate is a local Wasm module executing inside the user's node that holds private secrets, signing keys, and per-user preferences (e.g., `chat-delegate` in `river-core 0.7.0`). Delegate state never replicates over the network. In `v0.2.177` (`#6821`, `#6819`), delegate pushed outputs and unregistrations were scoped strictly to the apps they serve, and local delegate secret storage was bounded.
- **User Interfaces & Local Gateway**: The local Rust node exposes a WebSocket API (`127.0.0.1:7509` by default) and HTTP shell so standard web browsers (or native desktop wrappers like River's Dioxus app) load apps from `freenet://` links or custom HTTPS domains (`#6547`). Freenet also operates a hosted web gateway (`web.freenet.org`, formerly `try.freenet.org`, `#6585`) for zero-install onboarding.

### 2.2 Join-Semilattice Merge Algebra & Two-Step Summary/Delta Sync

Rather than running global consensus (no blockchain, no native token), Freenet treats every contract as an **application-defined join-semilattice** satisfying the Strong Eventual Consistency (SEC) conditions of Shapiro et al. (2011): commutative, associative, and idempotent merges ensure peers receiving the same set of valid updates converge regardless of order or duplication.

Reconciliation uses a symmetric **two-step summary/delta protocol**:

1. Peer `A` sends a compact, application-defined state summary `sA` to Peer `B`.
2. Peer `B` executes `δB = getDeltaC(σB, sA)` inside the contract Wasm module and returns only the missing delta `δB`.
3. Peer `A` applies `σA <- applyDeltaC(σA, δB)` (and symmetrically `B` converges toward `A` on the same connection).

Per-round bandwidth is bounded by `|sA| + |sB| + |δA| + |δB|`. Crucially, because untrusted community contracts can accidentally violate idempotency (for instance, nondeterministic serialization or timestamp drift), **Freenet Core samples merges at runtime, reapplies identical inputs to verify a fixpoint, and suppresses commits and outbound broadcasts with escalating backoff intervals whenever non-idempotency is detected**.

### 2.3 Small-World Ring Topology & Live Routing Measurement

- **1D Wrap-Around Ring**: Peer and contract locations live on `[0, 1)` with wrap-around distance `d(x, y) = min{|x - y|, 1 - |x - y|}`. A peer's ring location is derived deterministically from its external network address (stabilized against `ObservedAddress` drift while connected in `#6526`).
- **Gap-Target Neighbor Selection**: Under-connected joiners target their own location with random jitter; established peers find the largest gap in log-distance space among current neighbors and connect toward its midpoint, naturally forming a Kleinberg-style small-world topology without a central coordinator. Gateways are required only for the initial join.
- **Adaptive Loss-Priced Routing**: In `v0.2.174` (`#6663`), Freenet added packet-loss pricing (`FREENET_ROUTING_LOSS_PRICING`, on by default) so peers with persistently high packet loss are ranked lower and replaced, complementing transfer-speed pricing sampled at relays (`#6648`).
- **Live-Network Snapshot (Verified Fact with Caveat)**: The Nov 9, 2026 whitepaper reports a 24-hour snapshot ending **May 24, 2026** with **`443` active peers** in the trailing 10-minute window and a **median `GET` path length of `7` peers (`6` hops)**. The authors explicitly note that a single snapshot at one network size cannot empirically distinguish `O(log N)` diameter from other growth rates.

## 3. December 2026 Production Hardening (`v0.2.169`–`v0.2.178`)

The ten rapid releases leading into and immediately following the Dec 25, 2026 `1.0` announcement document an unusually transparent set of P2P production lessons:

| Release | Date (Dec 2026) | Key Protocol, Security & Performance Changes |
| :--- | :--- | :--- |
| **`v0.2.169`** | ~Mid-Dec 2026 | Version-gated `zstd` wire compression (`#6455`), `OfferState` IHAVE threshold lowered to `8 KiB` with `O(1)` BLAKE3 cache (`#6459`), non-gateway `max_connections` lowered to `64` (`#6458`), proactive idle-contract TTL eviction with closer co-host quorum (`#6463`). |
| **`v0.2.170`** | ~Mid-Dec 2026 | **Plumtree eager/lazy broadcast tree pruning** for `UPDATE` fan-out (`#6471`), **code-hash-first `GET`/`PUT`** avoiding redundant Wasm transfers (`#6468`), MSRV bumped to Rust `1.95` + `cargo-deny` CI (`#6475`). |
| **`v0.2.171`** | ~Mid-Dec 2026 | Per-contract broadcast byte budget (`#6478`), version-gated streamed large broadcast deltas (`#6479`), mandatory fail-closed release signature checks in Docker/installers (`#6482`), cross-series `1.0.0` tests (`#6483`). |
| **`v0.2.172`** | ~Mid-Dec 2026 | **Hybrid post-quantum QUIC key exchange (`X25519MLKEM768`, `#6576`)**, **dual `Ed25519 + ML-DSA-87` auto-updater signatures (`#6578`)**, minimum peer version floor raised to `0.2.157` (`#6505`), default `1 MB/s` upload cap for non-gateway peers (`#6520`), web archive limit `4,096 -> 16,384` entries (`#6557`), custom domain hosting (`#6547`), KEK mismatch degraded mode (`#6530`), `mimalloc` on `linux-musl` / tuned `jemalloc` on `linux-gnu` (`#6548`), synchronous Wasmtime without JIT debug symbols (`#6571`). |
| **`v0.2.173`–`v0.2.174`** | ~Dec 16–20, 2026 | **`wasmtime 48.0.11`** security update (`#6689`, patching Dec 4, 2026 advisories), unified 5-axis hosting decision (`#6650`), packet-loss-priced routing (`#6663`), fair per-tier contract-loop scheduling (`#6687`), dynamic `systemd` `MemoryMax` (`3/4` RAM, `2–4 GiB`, `#6672`), compile-cache reclamation before state under tight disk (`#6670`). |
| **`v0.2.175`–`v0.2.176`** | ~Dec 20–22, 2026 | **Out-of-process bounded contract compiler worker** on by default (`#6681`) with Cranelift `OptLevel::Speed` (`#6691`), `4 GiB` linear-memory reservation for delegates (`#6716`), **`5 GiB` desktop hosting cap** (`32 GiB` gateways, `#6729`), `8,192` cap on unsubscribed hosted contracts (`#6737`), storage compaction after trim (`#6736`), relay piping of code-hash `GET` streams without full buffering (`#6721`), all-zero X25519 shared-secret rejection (`#6731`), per-contract broadcast refill at `2%` of upload cap (`#6628`). |
| **`v0.2.177`–`v0.2.178`** | Dec 24–27, 2026 | **Node telemetry switched off by default** (opt-in HTTPS to `telemetry.freenet.org/v1/logs`, `#6516`/`#6837`), client `ContractRequest::Unsubscribe` (`#6835`, `freenet-stdlib 0.12.4`), per-app browser geolocation consent (`#6830`), `ssh-keygen` (`SHA256SUMS.txt.sshsig`) fallback when OpenSSL 3 is unavailable (`#6826`), NotFound subscribe/GET backoff after 3 misses (`#6807`/`#6817`), delegate output/unregister app scoping (`#6821`), rate-limited contract/delegate logs (`#6822`), bounded concurrent streaming PUTs per client (`#6802`). |

## 4. Failure Modes, Security Boundaries & Open Problems

Distinguishing **verified engineering findings** from **project claims** is essential before borrowing any pattern:

1. **Delegate self-write oscillation loops (`#5558`, Sep 2026)**: Because `send_delegate_contract_notifications` fanned out committed contract writes to all subscribers—including the originating delegate—and reset `MAX_CONTRACT_REQUEST_ITERATIONS = 100` on re-entry, any delegate implementing a natural "on notification, recompute and write back" pattern oscillated forever whenever its serialization was not byte-identical (e.g., `HashMap` order or timestamp), burning up to `5.0 s` per execution on the serial contract loop, writing to `redb`, and broadcasting over the mesh every round. **Lesson for `id`/Launchpad**: Always carry writer-origin provenance (`originator_loopback` in `#6447`) and suppress self-echoes unless explicitly requested, plus enforce canonical deterministic serialization (e.g., DAG-CBOR/DRISL or sorted CBOR).
2. **Large contract reliability (`#6606`, `#6695`)**: Both `v0.2.174` and `v0.2.175` release notes explicitly list a known issue: `GET` requests for very large contracts (tens of MB) can fail or return `NotFound` when nearby relays refuse them under load, and updates to tens-of-MB contracts can reach subscribers late or not at all. Freenet's small-world contract layer is tuned for KB-to-low-MB state deltas, **not** bulk blob/artifact distribution like `iroh-blobs` (`bao-tree`).
3. **No built-in anonymity & open Sybil/incentive problem**: Unlike Hyphanet or Tor/Arti, Freenet `1.0` intentionally omits anonymity (peers see neighbor IPs and public contract state). The Nov 2026 whitepaper explicitly marks **Sybil-resistant peer identity**, **network-level abuse/incentive mechanisms**, and **cross-device delegate synchronization** as **not yet implemented**.
4. **Reference app licensing split**: While `freenet-core` is **MIT / Apache-2.0**, key ecosystem crates carry copyleft licenses—`river-core` (`0.7.0`, Dec 7, 2026) is **`LGPL-3.0-only`** and `freenet-scaffold-macro` (`0.2.2`, Feb 12, 2026) is **`LGPL-2.1-only`**. Any dependency evaluation for `developing-today/code` must enforce `cargo-deny` license allowlists per crate.

## 5. Comparative Trade-Offs: Freenet 1.0 vs. Iroh, Willow, Automerge/Keyhive & Holepunch/Pear

| Dimension | Freenet `1.0` (`v0.2.178`) | Iroh `1.5`–`1.7` + `iroh-blobs` | Willow / Meadowcap (`willow25`) | Automerge `3.6` + Keyhive `0.6` | Holepunch / Pear |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Primary Abstraction** | Global small-world KV store of Wasm join-semilattice contracts + local delegates. | Direct peer-to-peer QUIC streams/datagrams + BLAKE3 `bao-tree` blobs. | 3D namespace/subspace/path data model + 3D RBSR + Meadowcap capabilities. | Local-first CRDT documents + BeeKEM/Keyline causal E2EE + Subduction sync. | Multi-writer Merkle append-only logs (Hypercore/Autobase) + Bare JS runtime. |
| **Persistence When Author Is Offline** | **Built-in**: Cached on ring peers near contract key (5 GiB desktop / 32 GiB gateway caps). | **Explicit**: Requires always-on peer, pinners, or S3/R2/relay infra. | **Explicit**: Any replica/drop-format store holding namespace capability. | **Explicit**: Sync servers, Cloudflare Durable Objects, or always-on peers. | **Explicit**: Seeding peers / blind peers. |
| **Large Binary / Asset Transfers** | Weak for tens-of-MB contracts (`#6606`, `#6695`); designed for compact state deltas. | **Best-in-class**: `bao-tree` 16 KiB verified streaming & partial slice sync. | Strong via WTP (`BAB` verifiable slices). | Not designed for large media blobs (pair with blob store). | Strong via Hyperdrive/Hyperblobs Merkle chunks. |
| **Post-Quantum Readiness (Dec 2026)** | `X25519MLKEM768` QUIC + `Ed25519+ML-DSA-87` updater signatures. | `X25519MLKEM768` QUIC (`1.5`–`1.7`). | Cryptographic suite pluggable (`willow25`). | Classical Ed25519/X25519 in Keyhive `0.6` (PQ planned). | Classical Noise/Ed25519. |
| **Cross-Device Private State** | **Missing**: Manual encrypted delegate export/import. | App-layer (e.g., pair with Keyhive/Willow). | Native via capability delegation. | **Strong**: BeeKEM/Keyline multi-device group key management. | App-layer key sync. |
| **Cross-Platform / Wasm / Android** | Desktop Rust daemon (`musl`/`dmg`/`msi`) + browser UI via localhost WS or hosted `web.freenet.org`; Android node experimental/unproven. | Rust core + `iroh-ffi` (UniFFI Kotlin/Swift) + browser Wasm via relays/WebTransport. | Rust/Go (`willow-go`/`gomobile`) + test vectors. | Native Rust + Wasm (`automerge-repo 3.0`) + Swift/Kotlin. | Bare runtime (iOS/Android/Desktop). |

## 6. Concrete Takeaways for `developing-today/code`

1. **Keep Iroh + Willow/Automerge as the primary `id` stack, not Freenet**: `id` requires multi-device E2EE key sync, strong Android/mobile ergonomics, and reliable large-blob verified streaming—all areas where Iroh + `iroh-blobs` + Keyhive/Willow lead while Freenet `1.0` still has open gaps (no delegate cross-device sync, tens-of-MB contract reliability, unproven Android background daemon).
2. **Adopt Freenet's Wasmtime isolation hardening for Launchpad & ROC Arcade**: Compiling untrusted Wasm cartridges/plugins in a **separate bounded worker process** (`#6681`), parking idle epoch-ticker threads (`#6532`), enforcing **fair per-tier loop scheduling** (`#6687`), and sampling CRDT/semilattice merges for **runtime non-idempotency fixpoint violations** are immediately reusable engineering patterns.
3. **Adopt dual `Ed25519 + ML-DSA-87` release verification for Fleet & Launchpad**: Freenet `v0.2.172` (`#6578`) + `v0.2.178` (`#6826` `ssh-keygen` fallback) is a clean, fail-closed blueprint for post-quantum binary auto-updater verification alongside Sigstore/TUF.
4. **Watch `freenet-git` & `web-container-contract` for zero-server static publishing**: Freenet's ability to host up to `16,384`-file static sites (`#6557`) and serve them on custom HTTPS domains (`#6547`) is worth tracking as an optional decentralized mirror target alongside Cloudflare R2/Pages and DASL/MASL web bundles.

## 7. Related Research Catalog Entries

- [Iroh `1.5` to `1.7`: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Willow Protocol & Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format & `willow25`](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
- [Automerge `3.6`, Repo `3.0` GA, Keyhive, Padme Zeroization, Keyline, Subduction & Iroh `1.0` (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Holepunch Hypercore `10`, Autobase, Bare & Pear (2025–2026): Multiwriter Merkle Logs & P2P App Delivery](./holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md)
- [p2panda `0.8.3` (Dec 2026): Supervisor Actors, Unified Core, RNG/UniFFI Gaps & Reflection `v0.6`](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
- [DASL / MASL Stabilising (Nov 2026): Self-Certified Web Bundles, HTTP Headers & CAR vs. Webxdc](./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md)
- [Webxdc ZIP Sandbox over Iroh vs. ROC Arcade Cartridge Distribution](./webxdc-zip-sandbox-over-iroh-vs-roc-arcade-cartridge-distribution-for-id-2026.md)

## 8. Primary Sources

1. [Freenet 1.0 Official Release Announcement — Ian Clarke (Dec 25, 2026)](https://freenet.org/about/news/freenet-1-0/)
2. [Freenet Whitepaper: A Peer-to-Peer Platform for Real-Time Decentralized Applications (Nov 9, 2026)](https://freenet.org/whitepaper/) ([PDF](https://freenet.org/pdf/freenet-whitepaper.pdf))
3. [`freenet/freenet-core` GitHub Releases (`v0.2.169`–`v0.2.178`, Dec 2026)](https://github.com/freenet/freenet-core/releases)
4. [`freenet/freenet-core` Issue `#5558` — Delegate Self-Write Notification Oscillation Loop (Sep 2026)](https://github.com/freenet/freenet-core/issues/5558)
5. [Build on Freenet — Developer Portal & SDKs](https://freenet.org/build/)
6. [`river-core` (`0.7.0`, Dec 7, 2026) — Lib.rs](https://lib.rs/crates/river-core)
7. [`freenet-scaffold-macro` (`0.2.2`, Feb 12, 2026) — Lib.rs](https://lib.rs/crates/freenet-scaffold-macro)
8. [Hyphanet (Original Freenet `0.7`) — Wikipedia](https://en.wikipedia.org/wiki/Hyphanet)
