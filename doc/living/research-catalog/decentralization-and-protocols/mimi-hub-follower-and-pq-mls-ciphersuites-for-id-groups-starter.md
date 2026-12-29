# MIMI Hub-Follower & PQ-MLS Cipher Suites (`draft-ietf-mls-pq-ciphersuites-09`) for `id` Groups

- **Slug**: `mimi-hub-follower-and-pq-mls-ciphersuites-for-id-groups-starter`
- **Category**: Secure Group Messaging & Standards
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Parent Article**: [IETF MIMI & Post-Quantum MLS (Late 2026)](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)
- **Related Items**:
  - [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
  - [SimpleX v7.14 Zero-ID Relay Audit Lessons vs. Matrix 2.0](./simplex-v714-zero-id-relay-audit-lessons-vs-matrix-20-and-delta-chat-v2-for-id-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Combining **IETF MIMI**'s hub-and-follower federation architecture (`draft-ietf-mimi-arch-03`, `draft-ietf-mimi-room-policy-04`, `draft-ietf-mimi-protocol-07`) with **Post-Quantum MLS** (`draft-ietf-mls-pq-ciphersuites-09`, published December 23, 2026) gives `id` a standards-track blueprint for interoperable, end-to-end encrypted group rooms without Matrix-style distributed DAG split-brains ([`draft-ietf-mls-pq-ciphersuites-09`](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/), [`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)). Specifically, `id` should decouple **Room Policy** (single-role-per-participant capabilities, moderation verbs, `LoggingPolicy`) from **MLS Group State** (`RFC 9420` ratchet tree), target hybrid cipher suite **`0x0011`** (`MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`) for immediate harvest-now-decrypt-later (HNDL) defense, and plan a clean cryptographic upgrade path to pure-PQ **`0x0021`** (`ML-KEM-768` + `ML-DSA-65`) alongside ratchet-tree bandwidth optimizations.

## 2. Architecture: MIMI Room Policy vs. MLS Ratchet Tree

### 2.1 Hub-and-Follower Federation & Policy Enforcement

- **Single Authoritative Hub per Room**: Each room is owned by one provider (**hub server**), while other participating providers act as **follower servers** communicating over HTTPS + mutually-authenticated TLS (mTLS) (`draft-ietf-mimi-protocol-07`). The hub sequences MLS commits, avoiding distributed DAG state divergence, while owning providers bound acceptable room policies ([`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)).
- **Single-Role-Per-Participant Model**: Every participant holds one active role with explicit capability booleans (`canSendMessage`, `canReceiveMessage`, `canCopyMessage`, `canReportAbuse`, `canReplyToMessage`, `canFollowLink`, `canCopyLink`, `canUploadAttachment`) and standardized moderation verbs (`Knock`, `Ban`, `Kick`, `Grant Voice`, `Revoke Voice`). Critically, the draft distinguishes **Hub-enforceable capabilities** (sending messages, withholding fanout) from **client-enforced capabilities** (copying text, following links) ([`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)).
- **Explicit Audit & MLS Bindings**: `LoggingPolicy` (`forbidden`, `optional`, `required` with at most one logging client URI per provider) and MLS-policy hooks (mandatory/forbidden MLS extensions, external-joiner authorization, proposal-commit rules) keep room governance auditable across federated clients ([`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)).

### 2.2 PQ-MLS Cipher Suite Selection (`draft-ietf-mls-pq-ciphersuites-09`)

| Cipher Suite Tier                                 | Representative Suite ID & Primitives                                           | Security Property                                                        | Wire / Mobile Impact                                                                               |
| :------------------------------------------------ | :----------------------------------------------------------------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| **Classical Baseline (`RFC 9420`)**               | `0x0001` (`X25519` + `Ed25519`)                                                | Vulnerable to HNDL quantum decryption                                    | Smallest KeyPackages & Commits                                                                     |
| **Hybrid KEM + Traditional Sig (Phase 1 Target)** | `0x0011` (`MLKEM768X25519` + `AES256GCM` + `SHA384` + `Ed25519`)               | Immediate HNDL resistance; safe if either `ML-KEM-768` or `X25519` holds | Larger KeyPackages (~2.6+ KB in OpenMLS X-Wing measurements); Ed25519 sigs stay compact            |
| **Pure-PQ KEM + Traditional Sig**                 | `0x0016` (`ML-KEM-768` + `P-256`) / `0x0017` (`ML-KEM-1024` + `P-384`)         | Post-quantum confidentiality; traditional auth                           | Smaller than hybrid KEM; still exposed to active quantum signature forgery                         |
| **Pure-PQ KEM + Pure-PQ Sig (Phase 2 Target)**    | `0x0021` (`ML-KEM-768` + `ML-DSA-65`) / `0x0022` (`ML-KEM-1024` + `ML-DSA-87`) | Full confidentiality + authentication against active quantum attackers   | Multi-KB signatures per handshake; requires `draft-ietf-mls-ratchet-tree-options` for large groups |

_Sources_: [`draft-ietf-mls-pq-ciphersuites-09`](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/), [IETF 126 MLS Minutes](https://datatracker.ietf.org/doc/minutes-126-mls-202607210900/), [OpenMLS PQ Post](https://blog.openmls.tech/posts/2024-04-11-pq-openmls/).

## 3. Trade-Offs, Performance & Failure Modes

1. **Traditional Signature Forgery Window (Section 7.1)**: The first eight cipher suites in `draft-ietf-mls-pq-ciphersuites-09` pair a PQ/hybrid KEM with traditional signatures. As Section 7.1 explicitly warns, an attacker capable of forging traditional signatures (or credential bindings) can inject KeyPackages or group operations and compromise confidentiality of _subsequent_ epochs ([`draft-ietf-mls-pq-ciphersuites-09`](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/)). Thus `0x0011` is an HNDL transition suite, not the permanent end state.
2. **Bandwidth Scaling on 50–500 Member Rooms**: Hybrid `ML-KEM-768` KeyPackages (~2.7 KB in earlier OpenMLS X-Wing benchmarks, ~273 µs creation) and full ratchet-tree transfers inflate Welcome/Commit payloads on mobile links ([OpenMLS PQ Post](https://blog.openmls.tech/posts/2024-04-11-pq-openmls/)). Large `id` rooms should adopt out-of-band or partial ratchet-tree delivery (`draft-ietf-mls-ratchet-tree-options`) and avoid per-message signature bloat.
3. **Hub Single-Point-of-Availability**: MIMI's single-hub model eliminates Matrix-style federation split-brains, but makes room commit progress depend on hub reachability until room ownership migrates or peers fall back to a local Iroh/QUIC hub.
4. **Client-Enforced Policy Illusion**: Capabilities like `canCopyMessage` and `canCopyLink` cannot be cryptographically enforced against modified clients—`id` must treat them as UI hints, never security boundaries ([`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)).

## 4. Cross-Platform, Wasm & Android Implications

- **Shared Rust Core (`openmls` / `mls-rs`)**: Both Rust MLS crates compile cleanly to native desktop, Android JNI/UniFFI, and `wasm32-unknown-unknown`. Using standard `draft-ietf-mls-pq-ciphersuites-09` IANA IDs (`0x0011` → `0x0021`) once exposed avoids custom OID forks across `id` clients.
- **Mobile Battery & Relay Budgets**: Because `ML-KEM-768` + `Ed25519` keeps commit verification sub-millisecond while bounding bandwidth relative to `ML-DSA-65`, `0x0011` is the practical default for Android and browser/`Launchpad` sessions over cellular relays.

## 5. Epistemic Classification

- **Verified Facts**: `draft-ietf-mls-pq-ciphersuites-09` (updated Dec 23, 2026, expires Jun 26, 2027) defines 11 cipher suites (first 8 combining PQ/hybrid KEM with traditional signatures; last 3 using PQ signatures) and explicitly documents the traditional-signature injection risk in Section 7.1 ([Datatracker](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/)). `draft-ietf-mimi-room-policy-04` (Jul 6, 2026) specifies single-owner hubs, moderation verbs (`Knock`/`Ban`/`Kick`/`Voice`), `LoggingPolicy` (`forbidden`/`optional`/`required`, max one logging client per provider), capability booleans, and hub-vs-client enforcement boundaries ([Datatracker](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)).
- **Work-in-Progress Caveat**: Both MIMI and PQ-MLS specifications are active IETF Internet-Drafts (not yet final RFCs) and remain subject to wire-format or registry adjustments before IESG approval.
- **Speculation / Forward Design**: Running MIMI's hub-and-follower protocol over Iroh `v1.7.0` (`X25519MLKEM768`) QUIC streams for serverless/self-hosted `id` rooms should preserve MIMI's clean epoch ordering while removing mandatory public HTTPS+mTLS domain infrastructure for personal groups.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **`id`**: Map `id` spaces/rooms directly to MIMI's room-policy schema (single role per participant, explicit hub-enforced vs. UI-hint capabilities) backed by `openmls`/`mls-rs` targeting `0x0011` first and `0x0021` on the roadmap.
- **`Super`**: Host optional MIMI hub endpoints (HTTPS+mTLS for external federation and Iroh/QUIC for native `id` peers) with `LoggingPolicy = forbidden` by default.
- **`Launchpad` & `Roc`**: Keep MLS cryptographic operations in the Rust/Wasm host shell and expose only capability-checked room events and participant roles to Roc UI/app modules.
- **`Fleet`**: Track `openmls` / `mls-rs` support for `draft-ietf-mls-pq-ciphersuites-09` (`0x0011`/`0x0021`) and add 50–500 member Welcome/Commit size regression benchmarks to `Fleet` CI.

## 7. Primary Citations

- [IETF `draft-ietf-mls-pq-ciphersuites-09` — ML-KEM and Hybrid Cipher Suites for MLS (Dec 23, 2026)](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/)
- [IETF `draft-ietf-mimi-room-policy-04` — Room Policy for MIMI (Jul 6, 2026)](https://datatracker.ietf.org/doc/draft-ietf-mimi-room-policy/)
- [IETF 126 MLS Working Group Minutes (HKDF/HPKE KDF Resolution)](https://datatracker.ietf.org/doc/minutes-126-mls-202607210900/)
- [OpenMLS Blog — Post-Quantum OpenMLS Measurements](https://blog.openmls.tech/posts/2024-04-11-pq-openmls/)
