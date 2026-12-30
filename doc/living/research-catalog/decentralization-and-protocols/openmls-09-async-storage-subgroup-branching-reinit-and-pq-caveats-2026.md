# OpenMLS 0.9.0 & Main-Branch Async Storage, RFC 9420 Branching/ReInit & Provisional PQ Caveats (Late 2026 Refresh)

- **Slug**: `openmls-09-async-storage-subgroup-branching-reinit-and-pq-caveats-2026`
- **Category**: End-to-End Group Encryption, MLS (RFC 9420) & Post-Quantum Crypto
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [OpenMLS Async Storage Cancel-Safety & RFC 9420 Subgroup Branching for id Starter](./openmls-async-storage-and-subgroup-branching-for-id-starter.md)
  - [OpenMLS 0.7–0.9 & RFC 9420 TreeKEM/Libcrux Storage Migration (2026)](./openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026.md)
  - [OpenMLS 0.9 vs. Keyhive & Vodozemac for id Group Encryption (2026)](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Following **OpenMLS `0.9.0`** (released August 3, 2026, raising MSRV to Rust `1.91`, dropping non-self-describing storage formats, adding `migration-import` for `bincode`→CBOR transitions, and hardening `AppDataUpdate` into `UnresolvedAppDataCommit`), late-2026 `main`-branch work landed three major RFC 9420 and ergonomics milestones: an opt-in **`async` storage API** (`#1923`), **subgroup branching (`RFC 9420 §11.3`)**, and **group reinitialization (`RFC 9420 §11.2`)** ([OpenMLS Releases](https://github.com/openmls/openmls/releases), [OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)). Simultaneously, downstream multi-platform wrappers (such as `openmls` `4.1.0` for Dart/Flutter, Dec 11, 2026) highlight an essential production reality: all ten post-quantum MLS suites remain on **provisional, non-IANA code points** and require migration once IETF standardizes final values ([openmls 4.1.0 Dart Wrapper](https://pub.dev/packages/openmls/versions/4.1.0)).

## 2. Key 2026 Capabilities & Security Fixes

| Feature / Fix                                    | Release / PR                                       | Engineering & Security Impact                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------ | -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Async Storage Mode**                           | `#1923` (`main`)                                   | Adds `async` Cargo feature making storage-touching calls (`MlsGroup::new`, `process_message`, `merge_pending_commit`, `load`) `async fn` with `Send` futures; **global feature unification** switches every crate in the build, and **futures are NOT cancel-safe** ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)) |
| **Subgroup Branching & ReInit**                  | `#1913`/`#2231`/`#2295` (`RFC 9420 §11.2–§11.3`)   | `MlsGroup::branch_info` + `BranchGroupBuilder` spin off subgroups; `propose_reinit` + `ReInitGroupBuilder` enable clean ciphersuite/protocol upgrades without losing group continuity ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md))                                                                               |
| **Pre-Commit Validation & Deterministic Clocks** | `#2167`, `#2206`, `#2257`                          | `PublicGroup::validate_key_package_for_add` filters bad candidates before committing; `LeafNodeLifetimePolicy::VerifyAt` checks leaf lifetimes against caller-supplied Unix timestamps instead of system clock ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md))                                                      |
| **Storage & `AppDataUpdate` Hardening**          | `v0.9.0` (`#2125`, `GHSA-8x3w-qj7j-gqhf`, `#1944`) | Closed `GroupContextExtensions` immutability bypass (`#2125`), fixed tag-length comparison (`GHSA-8x3w-qj7j-gqhf`) and past-epoch credential validation (`#1944`), added `migration-import` codec helper ([OpenMLS Releases](https://github.com/openmls/openmls/releases))                                                                           |
| **Provisional PQ Suites**                        | `draft-ietf-mls-pq-ciphersuites`                   | 9 ML-KEM/ML-DSA suites use provisional draft code points and X-Wing (`0x004D`) comes from an expired draft—closed to OpenMLS/`ts-mls`, pre-1.0 RustCrypto/libcrux, and requiring ReInit migration once IANA assigns official IDs ([openmls 4.1.0](https://pub.dev/packages/openmls/versions/4.1.0))                                                  |

## 3. Trade-Offs, Failure Modes & Wasm/Mobile Implications

- **Async Cancel-Safety Footgun**: Dropping an in-flight `MlsGroup::process_message` or `merge_pending_commit` future (e.g., inside `tokio::select!`) can leave MLS storage inconsistent because OpenMLS async futures are explicitly **not cancel-safe**—wrap every MLS mutation in a non-cancellable worker task.
- **Wasm At-Rest Key Hygiene**: Browser/Wasm deployments should mirror the `openmls 4.1.0` pattern—encrypting MLS state with Web Crypto AES-256-GCM backed by a **non-extractable `CryptoKey`** via `crypto.subtle` so raw key bytes never sit in Wasm linear memory ([openmls 4.1.0](https://pub.dev/packages/openmls/versions/4.1.0)).

## 4. Concrete Relevance to `developing-today/code` (`id`)

- **Clean PQ Upgrade Path via `RFC 9420 §11.2` ReInit**: Start `id` groups on IANA-registered MLS 1.0 suites (or closed-beta hybrid PQ only behind explicit migration flags), relying on OpenMLS's new **Group Reinitialization** (`propose_reinit` / `ReInitGroupBuilder`) to upgrade live groups once IANA finalizes PQ code points.
- **Deterministic Offline Validation**: Use `LeafNodeLifetimePolicy::VerifyAt` in `id` unit/simulation tests and offline replay verification so clock skew never causes flaky validation failures.

## 5. Verification & Epistemic Notes

- **Verified Facts**: OpenMLS `0.9.0` (Aug 3, 2026) changes (Rust `1.91` MSRV, `migration-import`, `UnresolvedAppDataCommit`, `#2125`, `GHSA-8x3w-qj7j-gqhf`, `#1944`, `#1921`), `main`-branch additions (`#1923` async storage + non-cancel-safe warning, `RFC 9420 §11.2` ReInit, `§11.3` subgroup branching, `#2167`, `#2206`, `#2257`), and provisional PQ code-point / non-extractable Web Crypto `CryptoKey` notes are verified directly from `github.com/openmls/openmls` and `pub.dev/packages/openmls/versions/4.1.0`.
