---
slug: mls-rfc-9420-vs-beekem-and-p2panda-encryption-for-p2p-groups
title: "Deciding Group E2EE for id & Fleet: MLS (RFC 9420 / OpenMLS) vs. Keyhive BeeKEM vs. p2panda-encryption"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - mls-rfc-9420-treekem-openmls-mls-rs-and-decentralized-commit-ordering-2026.md
  - ../decentralization-and-protocols/ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md
  - ../decentralization-and-protocols/openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md
  - ../decentralization-and-protocols/p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026.md
---

# Deciding Group E2EE for `id` & `Fleet`: `MLS` (`RFC 9420` / `OpenMLS`) vs. `Keyhive` `BeeKEM` vs. `p2panda-encryption`

## Summary

Choosing a single group E2EE protocol for both **`Fleet` team channels** and **offline-first `id` P2P workspaces** forces an architectural mismatch: **`MLS` (`RFC 9420` / `OpenMLS` / `mls-rs`)** achieves audited, standardized `O(log2 N)` rekeying via `TreeKEM`, but explicitly omits concurrent commit ordering (`Section 14`) and relies on a centralized Delivery Service (DS) to serialize epochs. Conversely, **`Keyhive` (`BeeKEM`)** and **`p2panda-encryption`** embrace network partitions, out-of-order delivery, and concurrent group forks without a central authority—at the cost of pre-1.0 / pre-audit maturity and non-standardized wire formats. The clean architectural split for `developing-today/code` is **two explicit lanes**: use **`OpenMLS` (`RFC 9420`)** for server-ordered `Fleet` and `Launchpad` messaging channels (tracking finalized IETF hybrid `ML-KEM` suites), and adopt **`Keyhive` (`BeeKEM` + convergent capabilities)**—benchmarked against `p2panda-encryption`—for partition-tolerant, local-first `id` workspaces.

## Architecture & Evolution

- **`MLS` (`RFC 9420`, `OpenMLS`, `mls-rs`)**:
  - Uses a binary ratchet tree (`TreeKEM`) over HPKE (`RFC 9180`), binding tree hashes (`Section 7.8`) and parent hashes into `GroupContext` (`Section 8.1`) to provide Forward Secrecy (FS) and Post-Compromise Security (PCS) in `O(log2 N)` ciphertexts per commit.
  - **2026 Post-Quantum Status**: As recorded in the **IETF 126 MLS working group minutes (Jul 21, 2026)**, `draft-ietf-mls-pq-ciphersuites` now defines nine provisional ML-KEM/ML-DSA suites (including a ChaChaPoly PQ suite), while `OpenMLS` also ships experimental **X-Wing** (`ML-KEM-768 + X25519`, provisional code point `0x004D` from an expired individual draft) via `libcrux` and tracks modular RustCrypto ML-KEM/X-Wing crypto-provider support (`openmls/openmls#1940`). None of the provisional PQ code points are IANA-finalized yet; groups created on experimental suites will require migration once RFC numbers stabilize.
- **`Keyhive` & `BeeKEM` (`github.com/inkandswitch/keyhive`)**:
  - Developed by Ink & Switch as a Rust workspace (`keyhive_core`, `keyhive_wasm`, `beelay-core`, `beekem`) for local-first access control over Automerge/CRDT documents.
  - Combines a **Group Management CRDT** (convergent capabilities / "concap" with coordination-free revocation), **BeeKEM** (a concurrent, decentralized TreeKEM / FR-CGKA scheme shown by Sunoo Park et al. to perform competitively with `OpenMLS`), and **Causal Encryption** (granting access to causal predecessors like Cryptree).
  - Models a user's devices behind an Ed25519 proxy identity (`Alice`), insulating documents from per-device key churn. Explicitly leaves **cryptographic agility** and **FIPS compliance** out of its design goals, and warns the codebase is pre-audit.
- **`p2panda-encryption` (`p2panda.org`)**:
  - Rust crate family designed specifically for fragmented P2P networks with long offline periods.
  - Treats **out-of-order / pending states**, **local-perspective membership verification**, and **temporary forked group states** (e.g., two disconnected peers concurrently adding members before merging) as first-class protocol states rather than fatal epoch rejections.

## Mechanics, Protocols & State Models

| Dimension                           | `MLS` (`RFC 9420` / `OpenMLS`)                                | `Keyhive` (`BeeKEM`)                                             | `p2panda-encryption`                                               |
| :---------------------------------- | :------------------------------------------------------------ | :--------------------------------------------------------------- | :----------------------------------------------------------------- |
| Commit ordering model               | Total order required via Delivery Service (`Section 14`)      | Concurrent CRDT / causal DAG (`BeeKEM` FR-CGKA)                  | Causal / local-perspective verification; tolerates temporary forks |
| Rekeying complexity                 | `O(log2 N)` HPKE ciphertexts per commit                       | Concurrent `TreeKEM`-style `O(log N)` amortized                  | DCGKA / 2-SM message-encryption layers for P2P                     |
| Access control & devices            | External Authentication Service (AS) + leaf per device        | Built-in convergent capabilities + user-proxy device groups      | Modular `p2panda-spaces` / local-first group state                 |
| Post-quantum roadmap                | Active IETF draft (9 ML-KEM/ML-DSA suites) + `OpenMLS` X-Wing | Not a current goal (Ed25519 / X25519; no crypto agility)         | Classical primitives; modular Rust crate architecture              |
| Audit & standardization             | IETF Standard (`RFC 9420`); audited `OpenMLS` / `mls-rs`      | Academic paper (`sunoopark.com/p/26/beekem.pdf`); code pre-audit | Research-backed Rust crates; pre-1.0 ecosystem                     |
| Best fit in `developing-today/code` | Server-ordered `Fleet` & `Launchpad` channels                 | Offline-first `id` CRDT workspaces & capability delegation       | Ultra-fragmented / non-internet `id` P2P group sync                |

## Benchmarks, Performance & Operational Constraints

- **PQ Key-Package & Mobile Overhead (`OpenMLS` / IETF 126)**:
  - Hybrid `X-Wing + X25519` key packages in `OpenMLS` measure **`2,669 bytes`** (`273.39 µs` generation, `pereq.eu/blog/pq-openmls/`), substantially larger than classical X25519 packages.
  - IETF 126 MLS minutes explicitly warn that PQ public keys and signatures inflate MLS `Welcome` and `Commit` messages enough to strain **mobile OS background execution time, stack space, and memory limits**—requiring bounded group sizes and chunked/async processing on Android and iOS.
- **`Keyhive` Target Scale**: Designed to run efficiently across tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins, using proxy indirection so adding/revoking a single device does not trigger rekeying across every document.
- **Replay Protection**: `Keyhive` mitigates replay attacks over untrusted sync relays with signed timestamps and a bounded skew grace window (e.g., `5 minutes`).

## Design Trade-Offs & Failure Modes

- **Epoch Forking vs. Delivery Service Bottleneck**: Attempting to run raw `RFC 9420` `MLS` over pure P2P (`iroh-gossip`) without a serializer causes livelock or split epochs whenever two offline peers commit concurrently. Conversely, forcing a centralized DS onto `id` breaks true offline-first editing.
- **Provisional PQ Lock-In**: Adopting `OpenMLS`'s experimental `0x004D` (X-Wing) or draft `0x0006`/`0x0007` suites in federated channels creates a forced migration cliff when IANA assigns final RFC code points; restrict experimental hybrid PQ suites to closed `Fleet`-controlled deployments with an explicit `ReInit` migration plan.
- **Pre-Audit Cryptographic Risk**: Both `Keyhive` (`beekem`) and `libcrux` PQ bindings in `OpenMLS` explicitly disclose pre-1.0 / incomplete side-channel or security audit status; `id` must isolate group-key modules behind a versioned trait boundary so suites can rotate cleanly post-audit.
- **Metadata Exposure**: Standard `MLS` `PublicMessage` commits reveal group membership to the Delivery Service (`Section 16.4.3`); wrap `MLS` control traffic in `PrivateMessage` (and transport over `iroh` / OHTTP where metadata minimization matters).

## Cross-Platform, Wasm & Android Implications

- **Pure-Rust Portability**: `OpenMLS`, `mls-rs`, `keyhive_core` (`keyhive_wasm`), and `p2panda-encryption` all compile from Rust to **Linux, macOS, Windows, Android, iOS, and `wasm32`**.
- **Browser Key Storage**: On Wasm, raw MLS/Keyhive state must never sit unencrypted in IndexedDB; follow the pattern of storing a non-extractable Web Crypto `CryptoKey` (`crypto.subtle`) to encrypt persisted ratchet/capability state at rest.
- **Android Background Budgets**: Keep `OpenMLS` PQ groups bounded and process `Welcome`/ratchet updates incrementally to stay within Android Doze and background memory ceilings flagged at IETF 126.

## Concrete Relevance to `developing-today/code`

- **`id`**: Use **`Keyhive` (`BeeKEM` + convergent capabilities)** as the primary candidate for offline-first, multi-device P2P workspaces (leveraging its user-proxy device model so device revocation does not churn every document), while tracking `p2panda-encryption` for non-internet/high-partition sync edge cases.
- **`Fleet` & `Launchpad`**: Use **`OpenMLS` (`RFC 9420`)** for server-ordered control-plane and team channels where a `Fleet` Delivery Service already exists, starting with `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519` and upgrading to IANA-finalized hybrid `ML-KEM` once `draft-ietf-mls-pq-ciphersuites` locks code points.
- **`Super` & `ROC Arcade`**: Keep public `ROC Arcade` catalogs and Nix binary caches unencrypted (content-addressed via BLAKE3) and reserve group E2EE strictly for private workspaces, save-state sync, and team channels.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `RFC 9420` `TreeKEM` `O(log2 N)` rekeying, non-ordering of concurrent commits (`Section 14`), membership exposure (`Section 16.4.3`), IETF 126 MLS minutes on 9 provisional PQ suites + mobile size constraints (Jul 21, 2026), `OpenMLS` X-Wing `2,669 B` key package (`273.39 µs`, `pereq.eu`) and `#1940` RustCrypto provider issue, `Keyhive`/`BeeKEM` architecture (`keyhive_core`, `keyhive_wasm`, `beekem`, pre-audit status, omitted crypto agility/FIPS), and `p2panda-encryption`'s pending/forked group model are verified from primary sources.
- **Vendor / Author Claims**: `Keyhive`'s scale targets (tens of thousands of documents, millions of readers) and `BeeKEM`'s claim of performing competitively with `OpenMLS` come from the Ink & Switch notebook and Sunoo Park et al.'s paper (`sunoopark.com/p/26/beekem.pdf`).
- **Speculation / Architecture Recommendation**: The two-lane split (`OpenMLS` for `Fleet` channels vs. `Keyhive`/`BeeKEM` for offline-first `id` workspaces) is an architectural recommendation for `developing-today/code` to be validated against `id`'s real sync workload and future security audits.

## Primary Citations

- [Lupyd Engineering — `TreeKEM` Explained: `MLS` (`RFC 9420`) (Nov 4, 2026)](https://blogs.lupyd.com/blog/treekem-explained/)
- [IETF 126 MLS Working Group Minutes — PQ Cipher Suites & Mobile Constraints (Jul 21, 2026)](https://datatracker.ietf.org/doc/minutes-126-mls-202607210900/)
- [Pereq / Cryspen — Post-Quantum `OpenMLS` (`X-Wing` Key Package Benchmarks)](https://pereq.eu/blog/pq-openmls/)
- [GitHub — `openmls/openmls#1940`: RustCrypto `X-Wing` & `ML-KEM` Modular Provider Support (Jan 27, 2026)](https://github.com/openmls/openmls/issues/1940)
- [Sunoo Park et al. — `BeeKEM`: Decentralized, Secure and Efficient Group Key Agreement](https://sunoopark.com/p/26/beekem.pdf)
- [Ink & Switch — `Keyhive` Local-First Access Control Notebook](https://www.inkandswitch.com/keyhive/notebook/)
- [GitHub — `inkandswitch/keyhive` Rust Workspace](https://github.com/inkandswitch/keyhive)
- [p2panda — Local-First Group & Message Encryption (Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)

## Related Research Catalog Entries

- [Messaging Layer Security (`RFC 9420`) & `TreeKEM` in 2026](mls-rfc-9420-treekem-openmls-mls-rs-and-decentralized-commit-ordering-2026.md)
- [Ink & Switch `BeeKEM`, `Keyhive` & `LivelyMerge` Local-First (2026)](../decentralization-and-protocols/ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
- [`OpenMLS 0.9` vs. `Keyhive` & `vodozemac` for `id` Group Encryption (2026)](../decentralization-and-protocols/openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
- [`p2panda` Modular Rust Crates, Spaces, Encryption & Non-Internet Sync (2026)](../decentralization-and-protocols/p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026.md)
