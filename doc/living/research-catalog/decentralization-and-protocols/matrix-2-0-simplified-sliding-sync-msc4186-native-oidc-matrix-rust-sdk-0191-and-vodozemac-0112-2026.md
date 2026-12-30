# Matrix 2.0, Simplified Sliding Sync (`MSC4186`), Native OIDC (`MSC3861`), `matrix-rust-sdk` (`0.19.1`) & `vodozemac` (`0.11.2`) (2025–2026)

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Element Engineering — What's New in the Matrix Rust SDK (Dec 11, 2026)](https://engineering.element.io/posts/whats-new-in-the-matrix-rust-sdk)
  - [matrix-org/vodozemac Releases](https://github.com/matrix-org/vodozemac/releases)
  - [matrix-org/matrix-rust-sdk `crates/matrix-sdk/CHANGELOG.md`](https://github.com/matrix-org/matrix-rust-sdk/blob/main/crates/matrix-sdk/CHANGELOG.md)
  - [matrix-org/matrix-rust-sdk-crypto-nodejs Releases](https://github.com/matrix-org/matrix-rust-sdk-crypto-nodejs/releases)
  - [Matrix.org — Matthew Hodgson Author Archive (Oct 2026)](https://matrix.org/author/matthew-hodgson/)
  - [Matrix.org — Andrew Morgan Author Archive (Dec 2025)](https://matrix.org/author/andrew-morgan/)
  - [CVE-2025-48937 Vulnerability Record](https://www.sentinelone.com/vulnerability-database/cve-2025-48937/)

## Executive Summary

Between late 2025 and December 2026, the Matrix protocol and its reference Rust client/crypto stack crossed a structural inflection point. **Matrix 2.0** moved from aspirational roadmap items into production defaults centered on **Simplified Sliding Sync (`MSC4186`)**, **Native OpenID Connect (`MSC3861`)**, **MatrixRTC (`MSC4143`)**, and **Sticky Events (`MSC4354`)**, with the core specification approaching and shipping `v1.17`. Simultaneously, `matrix-rust-sdk` (`0.19.1`, Sep 18, 2026) matured into a multi-platform foundation—recording **1,191 merged PRs from 87 contributors** between December 2025 and December 2026—while `vodozemac` (`0.9.0` through `0.11.2`, Dec 2, 2026) hardened the underlying Olm/Megolm cryptography, added HPKE support, and patched critical sender-spoofing and deserialization advisories.

## Matrix 2.0 Protocol Pillar Evolution

| Pillar                  | MSC / Spec                                 | Architectural Role                                                                                           | 2025–2026 Maturity                                                                            |
| :---------------------- | :----------------------------------------- | :----------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------- |
| Simplified Sliding Sync | `MSC4186`                                  | Windowed, server-side filtered sync replacing full initial `/sync` state dumps                               | Production default in Element X and `matrix-rust-sdk`; eliminates multi-minute cold-start lag |
| Native OIDC Auth        | `MSC3861`                                  | Delegates authentication, MFA, and device session lifecycle to standard OIDC providers                       | Default path for Matrix 2.0 deployments; enables two-way QR code login flows                  |
| MatrixRTC               | `MSC4143`                                  | Federated real-time voice/video signaling decoupled from legacy 1:1 VoIP call events                         | Powers group calls alongside LiveKit/SFU backends                                             |
| Sticky Events           | `MSC4354`                                  | Time-bounded ephemeral state (e.g., call membership, presence-like beacons) without polluting room state DAG | Active Matrix 2.0 building block for RTC and live collaboration                               |
| Invisible E2EE          | Cross-signing + QR login + history sharing | Removes manual key-verification friction and "Unable to Decrypt" (UTD) errors                                | Encrypted history sharing enabled by default in `matrix-rust-sdk` 2026 releases               |

## `matrix-rust-sdk` Layered Architecture & 2026 Milestones

The `matrix-rust-sdk` workspace is intentionally stratified so downstream apps can adopt either only the sans-IO cryptographic state machine or the complete reactive UI model:

1. **`matrix-sdk-crypto`**: Pure sans-IO Olm/Megolm E2EE state machine backed by `vodozemac`. Compiled not only for native Rust clients (Element X, Fractal, iamb, Robrix, SchildiChat Revenge) but also to WebAssembly for Element Web and Node.js N-API prebuilt binaries (including `arm64-musl` and `riscv64` targets in `matrix-rust-sdk-crypto-nodejs`).
2. **`matrix-sdk-base`**: Room state, membership, and sliding-sync state transitions without coupling to an HTTP client.
3. **`matrix-sdk` (`0.19.1`, Sep 18, 2026)**: Async networking, pluggable storage (SQLite on native, IndexedDB on Web), media caching, and the persistent event cache.
4. **`matrix-sdk-ui`**: High-level reactive streams for room lists, timelines, spaces, threads, and local search, exposed across Swift/Kotlin via UniFFI bindings.

Key 2026 developer-facing improvements documented by Element Engineering include **two-way QR code login** (scanning from either the existing or new device), **encrypted history sharing** enabled by default for newly invited/logged-in devices, and tighter sender-verification invariants across the crypto state machine.

## `vodozemac` (`0.9.0` -> `0.11.2`) Cryptography & Hardening

`vodozemac` is Matrix's audited pure-Rust implementation of Olm and Megolm (replacing legacy C++ `libolm`). Across its 2025–2026 release arc through **`0.11.2` (Dec 2, 2026)**, maintainers focused on API soundness, binary size, and defensive parsing:

- **MSRV & Modernization**: Raised MSRV to **Rust `1.89`** (`#399`).
- **HPKE Primitive (`#377`)**: Added Hybrid Public Key Encryption using **X25519 KEM + ChaCha20-Poly1305 AEAD**, providing a modern non-Olm asymmetric envelope for key-transfer and QR-login protocols.
- **Wasm / Embedded Size Control (`#369`)**: Introduced the `precomputed-tables` Cargo feature flag; disabling it strips roughly **40 KB** of `curve25519-dalek` precomputed lookup tables for size-constrained WebAssembly and embedded builds.
- **API Soundness & Migration Fixes**: Removed non-strict Ed25519 signature verification (`#299`), changed `diffie_hellman()` to return a fallible `Option` (`#298`) to reject low-order points explicitly, and fixed an off-by-one bug in `Account::from_libolm_pickle()` one-time key IDs (`#382`).

## 2025–2026 E2EE Security Advisories

Homeserver-as-adversary threat modeling drove several high-impact patches across `vodozemac` and `matrix-rust-sdk`:

| Advisory / CVE                                     | Crate / Component                       | Severity | Root Cause & Remediation                                                                                                                                                                                                                           |
| :------------------------------------------------- | :-------------------------------------- | :------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CVE-2025-48937` / `GHSA-x958-rvg6-956w`           | `matrix-sdk-crypto`                     | High     | Authentication bypass allowing a malicious homeserver operator to impersonate users by altering encrypted event metadata; tightened identity binding                                                                                               |
| `CVE-2026-45056` / `GHSA-wfq4-36m3-9g42` (`#6553`) | `matrix-rust-sdk` (`matrix-sdk-crypto`) | High     | Missing validation of the claimed user ID in `sender_device_keys` of Olm-encrypted to-device events allowed homeserver sender spoofing; replaced `only_allow_trusted_devices` with `CollectStrategy` and added `ShieldStateCode::MismatchedSender` |
| `GHSA-pqp6-f7wc-6498` (`#453`)                     | `vodozemac` (`0.11.2`)                  | Medium   | Base64 decode panic when parsing malformed 31-byte or 33-byte Ed25519 public keys; replaced panic path with fallible error handling                                                                                                                |
| `GHSA-mxcm-mrw6-c446` (`#448`)                     | `vodozemac` (`0.11.2`)                  | Low      | Missing `zeroize` feature activation on underlying RustCrypto dependencies; enabled `zeroize` to scrub key material on drop                                                                                                                        |

## Relevance to `developing-today/code`

For `id` and future federated messaging or sync surfaces, `matrix-sdk-crypto`'s **sans-IO state machine** pattern and `vodozemac`'s strict threat model against untrusted relays/homeservers provide concrete design blueprints—particularly the lesson from `CVE-2026-45056` that **every outer-envelope sender field supplied by a relay must be cryptographically bound to the inner decrypted device identity**.

## Related Research

- Starter synthesis: [Matrix `matrix-sdk-crypto` + `vodozemac` vs. OpenMLS & `p2panda-encryption` for `id`](./matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md)
- Group E2EE comparison: [MLS (`RFC 9420`), BeeKEM & OpenMLS](../protocols-standards/mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md)
- Local-first encryption & access control: [p2panda Modular Rust Stack (2025–2026)](../protocols-and-p2p/p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026.md)
