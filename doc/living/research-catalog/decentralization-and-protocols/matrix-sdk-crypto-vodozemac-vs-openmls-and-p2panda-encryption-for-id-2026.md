# Matrix `matrix-sdk-crypto` + `vodozemac` vs. OpenMLS & `p2panda-encryption` for `id`

- **Slug**: `matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026`
- **Category**: Decentralized Group E2EE & Multi-Device State Sync
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Revision**: `r2` (deep comparative synthesis)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Research**:
  - [Matrix 2.0, Simplified Sliding Sync (`MSC4186`), Native OIDC (`MSC3861`), `matrix-rust-sdk` (`0.19.1`) & `vodozemac` (`0.11.2`)](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
  - [MLS (`RFC 9420`), BeeKEM & OpenMLS](../protocols-standards/mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md)
  - [p2panda Modular Rust Stack (2025–2026)](../protocols-and-p2p/p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026.md)
  - [Iroh `v1.7.0` Post-Quantum (`X25519MLKEM768`) & Dec 31, 2026 Relay Migration Checklist](./iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

When designing end-to-end encrypted group messaging, shared workspaces, and multi-device onboarding for **`id`**, three Rust-native cryptographic stacks represent distinct points on the centralization-vs.-offline-resilience spectrum:

1. **`matrix-sdk-crypto` + `vodozemac` (`0.11.2`)**: Battle-tested, audited, sans-IO Olm/Megolm state machine with cross-platform Wasm/Node.js/UniFFI bindings and a new **HPKE** (X25519 + ChaCha20-Poly1305) primitive for QR device provisioning (`MSC4388`), but bound to $O(N)$ Megolm key distribution and Matrix's federated homeserver model ([vodozemac Releases](https://github.com/matrix-org/vodozemac/releases), [matrix-sdk-crypto-wasm CHANGELOG](https://github.com/matrix-org/matrix-sdk-crypto-wasm/blob/main/CHANGELOG.md)).
2. **`OpenMLS` (`0.9.2`) / `BeeKEM` (`RFC 9420`)**: Standardized IETF **MLS** `TreeKEM` achieving $O(\log N)$ group key updates with forward secrecy (FS), post-compromise security (PCS), subgroup branching (`RFC 9420 §11.3`), and a March 2026 Security Assurance Assessment, but requiring a total-order **Delivery Service (DS)** that stalls membership commits during network partitions unless replaced by experimental DCGKA constructions like `BeeKEM` ([openmls 0.9.2 Docs](https://docs.rs/crate/openmls/latest), [OpenMLS Security Assurance Assessment](https://blog.openmls.tech/SRL-OpenMLS_security_assurance_assessment.pdf)).
3. **`p2panda-encryption` + `p2panda-auth` + `p2panda-spaces`**: Pure-Rust, transport-agnostic, fork-tolerant group encryption built for offline-first P2P DAGs over **Iroh**, offering both **Data Encryption** (PCS + late-joiner history access) and **Message Encryption** (per-message FS ratchet) with pure-function atomic persistence—at the cost of pre-`1.0` API churn ([p2panda-encryption on crates.io](https://crates.io/crates/p2panda-encryption), [p2panda Group Encryption](https://p2panda.org/2025/02/24/group-encryption.html)).

For `developing-today/code`, **no single stack wins every layer**: `id` should borrow `vodozemac`'s HPKE envelope and `MismatchedSender` / `CollectStrategy` trust-UX invariants for device onboarding and relay-spoofing defense, evaluate `p2panda-auth` + `p2panda-encryption` (Data Encryption mode) for offline-first Iroh P2P spaces, and reserve `OpenMLS` for large, coordinator-ordered rooms where a `Fleet` Delivery Service is acceptable.

## 2. Comparative Architecture Matrix

| Dimension                  | `matrix-sdk-crypto` + `vodozemac 0.11.2`                                                 | `OpenMLS 0.9.2` (`RFC 9420`) / `BeeKEM`                                           | `p2panda-encryption` + `p2panda-auth`                                                                     |
| :------------------------- | :--------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **Topology & Ordering**    | Federated homeservers (untrusted relay); eventual per-sender Megolm sessions             | Centralized Delivery Service imposing total epoch order (`BeeKEM` explores DCGKA) | Fully decentralized P2P DAGs; tolerates offline forks and out-of-order delivery                           |
| **Group Rekey Scaling**    | $O(N)$ pairwise Olm to-device fan-out for Megolm session rotation                        | $O(\log N)$ `TreeKEM` commits; flat send-message cost as group grows              | Decentralized group key agreement over causal DAGs; per-group or per-message ratchet                      |
| **History & FS/PCS Modes** | Megolm sender-key ratchet + opt-in encrypted history sharing (`MSC4268`)                 | Strict epoch FS + PCS; late joiners cannot read pre-join epochs by default        | Explicit dual modes: **Data Encryption** (PCS, late-joiner history) & **Message Encryption** (FS ratchet) |
| **Sans-IO & Persistence**  | Sans-IO `OlmMachine`; SQLite (native), IndexedDB (Wasm)                                  | Pluggable `OpenMlsProvider` (crypto + storage); async futures **not cancel-safe** | Pure functions returning state transitions for atomic DB transactions                                     |
| **Portability**            | Rust, Wasm (`matrix-sdk-crypto-wasm`), Node.js N-API (`arm64-musl`/`riscv64`), UniFFI    | Pure Rust (`openmls_rust_crypto`), Swift/Kotlin via UniFFI, Wasm-capable          | Pure Rust on Iroh/BLE/LoRa; experimental `p2panda-ffi` (UniFFI) & Tauri (Dash Chat)                       |
| **Audit & Maturity**       | Production (`0.11.2` / `0.19.1`); audited by Least Authority (2022) + active CVE cadence | Production-leaning (`0.9.2`); SRL Security Assurance Assessment (Mar 2026)        | Pre-`1.0` (`p2panda` warns APIs not yet stable); NLNet-funded, Radically Open Security audit planned      |

## 3. History & Evolution

1. **Matrix (`libolm` -> `vodozemac 0.11.2`)**: Replaced C++ `libolm` with pure-Rust `vodozemac` (independently audited in May 2022, benchmarking ~5–6× faster than `libolm`) ([Matrix.org Vodozemac Audit](https://matrix.org/blog/2022/05/16/independent-public-audit-of-vodozemac-a-native-rust-reference-implementation-of-matrix-end-to-end-encryption/)). Across 2025–2026 (`0.9.0` -> `0.11.2`, Dec 2, 2026), maintainers raised MSRV to Rust `1.89`, added HPKE (replacing ECIES for `MSC4388` QR login), added the `precomputed-tables` feature flag for Wasm size reduction, and patched `CVE-2026-45056`, `GHSA-pqp6-f7wc-6498`, and `RUSTSEC-2026-0445` ([vodozemac Releases](https://github.com/matrix-org/vodozemac/releases), [RUSTSEC-2026-0445](https://rustsec.org/advisories/RUSTSEC-2026-0445.html)).
2. **MLS (`RFC 9420` -> `OpenMLS 0.9.2`)**: IETF standardized `TreeKEM` in `RFC 9420` to solve $O(N)$ group E2EE scaling. By late 2026, `OpenMLS 0.9.2` added subgroup branching (`RFC 9420 §11.3`, `#1913`/`#2231`/`#2295`) and underwent a March 2026 Security Assurance Assessment confirming strict spec compliance ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md), [OpenMLS Assessment](https://blog.openmls.tech/SRL-OpenMLS_security_assurance_assessment.pdf)).
3. **Local-First DAG Encryption (`p2panda-encryption`)**: Emerged in 2025–2026 from `p2panda`'s modular Rust refactor alongside `p2panda-auth` (convergent Access Control CRDT, Aug 2025) and `p2panda-spaces` to serve partition-heavy P2P apps like Dash Chat without any central Delivery Service ([p2panda.org](https://p2panda.org/), [p2panda Group Encryption](https://p2panda.org/2025/02/24/group-encryption.html)).

## 4. Mechanics, Protocols & State Models

### 4.1 `vodozemac 0.11.2` HPKE, `precomputed-tables` & Trust-UX State Machine

- **HPKE device-provisioning envelope**: `vodozemac` replaced its custom ECIES module with **HPKE** (X25519 KEM + ChaCha20-Poly1305 AEAD), exposed in `matrix-sdk-crypto-wasm` (`#310`) to establish the secure rendezvous channel for `MSC4388` two-way QR login (enforcing the 255-byte UTF-8 cap on rendezvous ID / base URL, `#7130`) ([matrix-sdk-crypto-wasm CHANGELOG](https://github.com/matrix-org/matrix-sdk-crypto-wasm/blob/main/CHANGELOG.md)). Because HPKE is exposed directly in `vodozemac`, `id` can reuse it as a standalone QR-onboarding/key-transfer envelope without adopting Matrix rooms or Olm sessions.
- **Sender-identity binding (`CVE-2026-45056` / `GHSA-wfq4-36m3-9g42`)**: Matrix's `matrix-sdk-crypto` (`#6553`) fixed homeserver sender spoofing by validating the user ID inside decrypted `sender_device_keys` (`MSC4147`) against the outer event sender. Crucially, it replaced boolean flags (`only_allow_trusted_devices`, `error_on_verified_user_problem`) with an explicit **`CollectStrategy`** enum and introduced **`ShieldStateCode::MismatchedSender`** / **`VerificationLevel::MismatchedSender`** (while removing the misleading `ShieldStateCode::SentInClear`) ([matrix-rust-sdk-crypto-nodejs Releases](https://github.com/matrix-org/matrix-rust-sdk-crypto-nodejs/releases), [matrix-sdk-crypto CHANGELOG](https://github.com/matrix-org/matrix-rust-sdk/blob/main/crates/matrix-sdk-crypto/CHANGELOG.md)).
- **Wasm size control**: Disabling `vodozemac`'s default-enabled `precomputed-tables` feature strips roughly **40 KB** of `curve25519-dalek` precomputed tables from Wasm/embedded binaries ([vodozemac Releases](https://github.com/matrix-org/vodozemac/releases)).

### 4.2 `OpenMLS` (`TreeKEM`) & Subgroup Branching

- **Epoch-linear `TreeKEM`**: Each group membership change or key update produces a `Commit` advancing the group epoch. Every member derives the new epoch secret in $O(\log N)$ asymmetric operations, and the Delivery Service serializes competing commits so all members agree on one linear transcript.
- **Subgroup branching (`RFC 9420 §11.3`)**: `OpenMLS` (`#1913`/`#2231`/`#2295`) adds `MlsGroup::branch_info` so a subset of an existing group can fork an isolated encrypted subgroup (e.g., breakout channels or scoped work surfaces) without re-verifying out-of-band credentials from scratch ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)).

### 4.3 `p2panda-encryption` Dual Schemes & Pure-Function Atomic Commits

- **Data Encryption vs. Message Encryption**: **Data Encryption** reuses a group symmetric key until rotation on member removal, enabling late-joining peers to decrypt historical CRDT/wiki/workspace state while preserving PCS after eviction; **Message Encryption** establishes a per-member forward-secure ratchet (similar to Signal's Double Ratchet) that drops keys after decryption ([p2panda-encryption on crates.io](https://crates.io/crates/p2panda-encryption)).
- **Fork-tolerant causal state**: Peers publish X3DG key bundles and pre-keys, process out-of-order operations through pure functions, and commit resulting state atomically to local storage—preventing half-applied crypto state corruption on crash ([p2panda-encryption on crates.io](https://crates.io/crates/p2panda-encryption)).

## 5. Benchmarks & Performance

| Stack                 | Benchmark / Metric                                                  | Measured Result                                                                     | Source                                                                                                                                                                         |
| :-------------------- | :------------------------------------------------------------------ | :---------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `vodozemac`           | Throughput vs. legacy C++ `libolm`                                  | `~5–6×` faster on typical hardware                                                  | [Matrix.org Vodozemac Audit](https://matrix.org/blog/2022/05/16/independent-public-audit-of-vodozemac-a-native-rust-reference-implementation-of-matrix-end-to-end-encryption/) |
| `vodozemac`           | Disabling `precomputed-tables` feature                              | `~40 KB` binary size reduction (Wasm/embedded)                                      | [vodozemac Releases](https://github.com/matrix-org/vodozemac/releases)                                                                                                         |
| `OpenMLS`             | Full MLS Mode: Add member (`10` -> `100` clients)                   | `1.5×`–`2.4×` cost increase; send-message cost flat across group sizes              | [MDPI 2026 UAS MLS Benchmark](https://www.mdpi.com/2410-387x/10/2/20)                                                                                                          |
| `OpenMLS`             | Key Management Mode: Export-Encrypt-Decrypt (`10` -> `100` clients) | `2.3×`–`3.5×` slowdown dominated by key export (`1.2×`–`1.8×` for 100 B -> 2,048 B) | [MDPI 2026 UAS MLS Benchmark](https://www.mdpi.com/2410-387x/10/2/20)                                                                                                          |
| `OpenMLS` vs. `MLSpp` | Full MLS Mode group updates & removals                              | `OpenMLS` comprehensively outperforms `MLSpp` on rekey scaling                      | [MDPI 2026 UAS MLS Benchmark](https://www.mdpi.com/2410-387x/10/2/20)                                                                                                          |

## 6. Trade-Offs & Failure Modes

- **Zeroization regressions in transitive crates (`RUSTSEC-2026-0445`)**: `vodozemac 0.11.0` and `0.11.1` suffered degraded secret zeroization because upstream RustCrypto crates (`chacha20poly1305`, `sha2`, `hmac`) gated `zeroize` behind feature flags while `vodozemac` disabled default features; fixed in **`0.11.2`** (`GHSA-mxcm-mrw6-c446`) ([RUSTSEC-2026-0445](https://rustsec.org/advisories/RUSTSEC-2026-0445.html)). Always pin `>= 0.11.2`.
- **Homeserver / relay spoofing (`CVE-2026-45056`)**: Trusting outer relay metadata (sender ID, timestamps, room membership) without cryptographic binding to inner decrypted device keys allows a malicious relay to impersonate peers.
- **MLS Delivery Service partition stall & cancel-safety**: `OpenMLS` cannot advance epochs cleanly when partitioned from its Delivery Service, and `OpenMLS` explicitly documents that its **async futures are not cancel-safe**—requiring callers to avoid dropping in-flight `select!` branches mid-commit ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)).
- **`p2panda` pre-`1.0` churn & pending-state complexity**: Supporting arbitrary offline forks and out-of-order message arrival forces applications to manage "pending" undecryptable queues and accept breaking API revisions prior to `p2panda 1.0`.

## 7. Cross-Platform, Wasm & Android Implications

- **Wasm (`Super` / browser clients)**: `vodozemac` (`--no-default-features` without `precomputed-tables`, saving ~40 KB) and `matrix-sdk-crypto-wasm` have the most mature browser/IndexedDB story. `OpenMLS` and `p2panda-encryption` both compile in pure Rust (`openmls_rust_crypto` / RustCrypto) without C toolchains, though neither matches `matrix-sdk-crypto-wasm`'s turnkey JS/TS binding ergonomics yet.
- **Android (`Launchpad`)**: `matrix-sdk-crypto` ships battle-tested Kotlin UniFFI bindings; `OpenMLS` integrates cleanly into Swift/Kotlin via UniFFI + platform Keystore/Keychain ([Zero-Trust Rust + MLS Architecture](https://medium.com/@alfred.weirich/building-a-zero-trust-ios-architecture-swiftui-meets-rust-and-mls-part-3-8c20a939cdab)); `p2panda` runs on Android/iOS via Tauri (Dash Chat) and experimental `p2panda-ffi`.
- **Deterministic headless testing (`Fleet` CI)**: Both `matrix-sdk-crypto`'s sans-IO `OlmMachine` and `p2panda-encryption`'s pure-function state transitions can be property-tested (`proptest`) deterministically without network sockets or wall-clock timers.

## 8. Evidence Classification

### Verified Facts

- `vodozemac 0.11.2` fixes `RUSTSEC-2026-0445` (`GHSA-mxcm-mrw6-c446`, degraded zeroization in `0.11.0`–`0.11.1`) and `GHSA-pqp6-f7wc-6498` (Base64 Ed25519 decode panic), exposes HPKE (`MSC4388`), and adds `precomputed-tables` ([RUSTSEC-2026-0445](https://rustsec.org/advisories/RUSTSEC-2026-0445.html), [vodozemac Releases](https://github.com/matrix-org/vodozemac/releases), [matrix-sdk-crypto-wasm CHANGELOG](https://github.com/matrix-org/matrix-sdk-crypto-wasm/blob/main/CHANGELOG.md)).
- `CVE-2026-45056` (`GHSA-wfq4-36m3-9g42`, `#6553`) enforced `sender_device_keys` user-ID validation in `matrix-sdk-crypto`, introduced `CollectStrategy` and `ShieldStateCode::MismatchedSender`, and removed `ShieldStateCode::SentInClear` ([matrix-rust-sdk-crypto-nodejs Releases](https://github.com/matrix-org/matrix-rust-sdk-crypto-nodejs/releases)).
- `OpenMLS 0.9.2` implements `RFC 9420` including subgroup branching (`§11.3`), warns that its futures are not cancel-safe, and completed a March 2026 Security Assurance Assessment ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md), [OpenMLS Assessment](https://blog.openmls.tech/SRL-OpenMLS_security_assurance_assessment.pdf)).
- `p2panda-encryption` provides both Data Encryption (PCS + late-joiner history) and Message Encryption (FS ratchet) via pure functions with atomic DB commits and X3DG key bundles ([p2panda-encryption on crates.io](https://crates.io/crates/p2panda-encryption)).

### Vendor / Project Claims

- Matrix.org's 2022 announcement reports `vodozemac` is roughly 5–6× faster than `libolm` on typical hardware ([Matrix.org](https://matrix.org/blog/2022/05/16/independent-public-audit-of-vodozemac-a-native-rust-reference-implementation-of-matrix-end-to-end-encryption/)).
- The 2026 MDPI UAS benchmark reports `OpenMLS` Full Mode add-member scaling of `1.5×`–`2.4×` from 10 to 100 clients and flat send-message latency ([MDPI](https://www.mdpi.com/2410-387x/10/2/20)).

### Speculation & Open Design Questions

- Exact Wasm gzipped binary deltas comparing `vodozemac 0.11.2` (`precomputed-tables` off) vs. `openmls 0.9.2` vs. `p2panda-encryption` under `id`'s exact Cargo feature graph remain unmeasured and should be benchmarked in a dedicated `wasm32-unknown-unknown` spike before committing `Super` bundle budgets.

## 9. Primary Citations

1. [matrix-org/vodozemac Releases](https://github.com/matrix-org/vodozemac/releases) — `0.11.2`, `precomputed-tables` feature, HPKE, and Ed25519 strictness.
2. [RUSTSEC-2026-0445 (Nov 6, 2026)](https://rustsec.org/advisories/RUSTSEC-2026-0445.html) — Degraded secret zeroization in `vodozemac 0.11.0`–`0.11.1`.
3. [matrix-org/matrix-sdk-crypto-wasm CHANGELOG](https://github.com/matrix-org/matrix-sdk-crypto-wasm/blob/main/CHANGELOG.md) — `vodozemac` HPKE (`#310`), `MSC4388` QR login (`#7130`), `CVE-2026-45056` (`#6553`), `ShieldStateCode`, `MSC4268`.
4. [matrix-org/matrix-rust-sdk-crypto-nodejs Releases](https://github.com/matrix-org/matrix-rust-sdk-crypto-nodejs/releases) — `CVE-2026-45056`, `CollectStrategy`, `ShieldStateCode::MismatchedSender`, `arm64-musl` / `riscv64` targets.
5. [OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md) & [openmls 0.9.2 on docs.rs](https://docs.rs/crate/openmls/latest) — `RFC 9420 §11.3` subgroup branching and non-cancel-safe futures caveat.
6. [OpenMLS Security Assurance Assessment (Mar 11, 2026)](https://blog.openmls.tech/SRL-OpenMLS_security_assurance_assessment.pdf) — Independent spec-compliance and security assessment.
7. [MDPI (Mar 20, 2026) — OpenMLS vs. MLSpp Scaling Benchmarks](https://www.mdpi.com/2410-387x/10/2/20) — 10–100 client Full MLS and Key Management Mode timings.
8. [p2panda-encryption on crates.io](https://crates.io/crates/p2panda-encryption) & [Local-First Group & Message Encryption in p2panda](https://p2panda.org/2025/02/24/group-encryption.html) — Dual Data/Message Encryption schemes, X3DG pre-keys, pure-function atomic transactions, and fork tolerance.

## 10. Concrete Relevance to `developing-today/code`

- **`id` (`pkgs/id/crates/id-caps`, `id-store`, `id-sync`)**:
  - **Device provisioning**: Reuse `vodozemac 0.11.2`'s standalone **HPKE** (X25519 + ChaCha20-Poly1305) primitive for QR-based device onboarding without pulling in Matrix room machinery.
  - **Trust UX & relay defense**: Model `id`'s device-verification policy after `CollectStrategy` and surface an explicit `MismatchedSender` state whenever an outer relay/gossip envelope disagrees with the inner signed `EndpointId` / device key (preventing `CVE-2026-45056`-class spoofing).
  - **Offline-first P2P worlds**: Pair `p2panda-auth` + `p2panda-encryption`'s **Data Encryption** mode with `id`'s Iroh gossip/store layer where late-joining devices need encrypted world history across partitions; reserve `OpenMLS` (`0.9.2`) for large, coordinator-ordered rooms where `Fleet` can host a Delivery Service (wrapping `OpenMLS` calls in non-cancellable tasks).
- **`Launchpad` (Android) & `Super` (Wasm)**: Keep crypto state machines strictly sans-IO and pure-Rust (`vodozemac` with `precomputed-tables` disabled for Wasm; `p2panda-encryption` pure functions) so both Android JNI/UniFFI and browser Wasm share one audited core.
- **Roc & `Fleet`**: Keep Roc cartridge code above the plaintext host boundary while using `Fleet` CI to run deterministic `proptest` suites over out-of-order, forked, and spoofed-sender crypto envelopes.
