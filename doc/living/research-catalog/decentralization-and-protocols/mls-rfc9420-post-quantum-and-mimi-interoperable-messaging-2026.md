# IETF MIMI Interoperable Messaging & Post-Quantum MLS (`RFC 9420`, Late 2026)

- **Slug**: `mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026`
- **Category**: Secure Group Messaging & Standards
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [MIMI Hub-Follower & PQ-MLS Cipher Suites Starter](./mimi-hub-follower-and-pq-mls-ciphersuites-for-id-groups-starter.md)
  - [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
  - [SimpleX v7.14 Zero-ID Relay Audit Lessons vs. Matrix 2.0](./simplex-v714-zero-id-relay-audit-lessons-vs-matrix-20-and-delta-chat-v2-for-id-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Late 2026 brought major standardization milestones across both **IETF MIMI** (More Instant Messaging Interoperability) and **Post-Quantum MLS** (`RFC 9420`). On **December 23, 2026**, the MLS Working Group published [`draft-ietf-mls-pq-ciphersuites-09`](https://datatracker.ietf.org/doc/draft-ietf-mls-pq-ciphersuites/09/), defining **11 ML-KEM and hybrid cipher suites** spanning hybrid KEMs (`ML-KEM-768 + X25519`, `ML-KEM-768 + P-256`) and pure-PQ KEM + `ML-DSA-65`/`ML-DSA-87` signatures ([I-D HTML](https://www.ietf.org/archive/id/draft-ietf-mls-pq-ciphersuites-09.html)). Meanwhile, MIMI matured its federated messaging suite—`draft-ietf-mimi-arch-03` (Jul 2026), `draft-ietf-mimi-room-policy-04` (Jul 2026), `draft-ietf-mimi-protocol-07` (Nov 2, 2026), and `draft-ietf-mimi-content-10` (Nov 2, 2026)—providing a concrete hub-and-follower HTTPS+mTLS federation layer over MLS ([IETF MIMI Group](https://datatracker.ietf.org/group/mimi/)).

## 2. Architecture & Standards Breakdown

### 2.1 IETF MIMI Suite (Hub-and-Follower over HTTPS + MLS)

- **Separation of Room vs. MLS Group** ([`draft-ietf-mimi-arch-03`](https://datatracker.ietf.org/doc/draft-ietf-mimi-arch/)): A **Room** is the user-facing space (participants, roles, moderation policy), whereas an **MLS Group** manages the cryptographic ratchet tree and client device keys.
- **Hub-and-Follower Federation** ([`draft-ietf-mimi-protocol-07`](https://datatracker.ietf.org/doc/draft-ietf-mimi-protocol/)): Each room has exactly one authoritative **hub server**; all other participating providers act as **follower servers** communicating directly with the hub over **HTTPS with mutually-authenticated TLS (mTLS)** using `application/mimi-protocol` (TLS presentation language syntax).
- **Key Material & Consent**: Providers fetch single-room, non-reusable initial keying material via `POST /keyMaterial/{targetUser}`, carrying the target room ID and acceptable MLS cipher suites so providers can enforce per-room user consent.
- **Declarative Room Policy** ([`draft-ietf-mimi-room-policy-04`](https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-04)): Each participant holds exactly one role at a time with explicit capabilities (`canReceiveMessage`, `canCopyMessage`, `canReportAbuse`, `canReplyToMessage`, moderation actions `Knock`/`Ban`/`Kick`/`Voice`) and explicit allowed role transitions, plus `LoggingPolicy` (`forbidden`, `optional`, `required`) and `parent_dependent` sub-rooms (e.g., multimedia calls bound to a Group DM). Because all clients and servers share the same room policy view, non-compliant events are deterministically discarded.

### 2.2 Post-Quantum MLS (`draft-ietf-mls-pq-ciphersuites-09`, Dec 23, 2026)

- **11 Standardized PQ/Hybrid Cipher Suites** ([`draft-ietf-mls-pq-ciphersuites-09`](https://www.ietf.org/archive/id/draft-ietf-mls-pq-ciphersuites-09.html)):
  - **Hybrid KEM + Traditional Sig**: e.g., `0x0011` (`MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`), `0x0012`/`0x0013` (`MLKEM768P256` with `AES128GCM`/`AES256GCM` + `P-256`).
  - **Pure-PQ KEM + Traditional Sig**: `0x0016` (`ML-KEM-768` + `P-256`), `0x0017` (`ML-KEM-1024` + `P-384`).
  - **Pure-PQ KEM + Pure-PQ Sig**: `0x0021` (`ML-KEM-768` + `ML-DSA-65`), `0x0022` (`ML-KEM-1024` + `ML-DSA-87`).
- **KDF Interop Resolution**: At IETF 126 (July 2026), the WG resolved the mismatch between HPKE's two-stage KDF (`Extract`/`Expand`) and PQ HPKE's one-stage KDFs (`draft-ietf-hpke-pq-05`) by standardizing HMAC-based HKDF (`SHA-256`/`SHA-384`) for the MLS key schedule while retaining SHAKE/SHA-3 inside ML-KEM and hybrid combiners ([IETF 126 MLS Minutes](https://datatracker.ietf.org/doc/minutes-126-mls-202607210900/)).
- **Companion MLS Drafts**: `draft-ietf-mls-partial-mls` ("Light MLS", implemented in MLS++), `draft-ietf-mls-combiner`, `draft-ietf-mls-ratchet-tree-options`, and `draft-ietf-mls-extensions` (with OpenMLS and `mls-rs` tracking convergence on `supported_wire_formats` and opaque dictionary extensions).

## 3. Trade-Offs, Performance & Failure Modes

- **Bandwidth & KeyPackage Overhead**: Post-quantum ML-KEM / hybrid KeyPackages and Commits are significantly larger than X25519 (OpenMLS's earlier X-Wing + X25519 measurements showed ~2,669-byte KeyPackages and ~273 µs creation time, and pure-PQ `ML-DSA-65`/`87` signatures add several kilobytes per signed handshake) ([OpenMLS PQ Post](https://blog.openmls.tech/posts/2024-04-11-pq-openmls/)). Large mobile groups must pair PQ cipher suites with ratchet-tree optimization (`draft-ietf-mls-ratchet-tree-options`).
- **Traditional Signature Forgery Window**: As noted in Section 7.2 of `draft-ietf-mls-pq-ciphersuites-09`, hybrid-KEM + traditional-signature suites protect against harvest-now-decrypt-later (HNDL), but a cryptographically relevant quantum computer able to forge Ed25519/P-256 signatures could still inject KeyPackages or group operations—requiring eventual migration to `0x0021`/`0x0022` (`ML-DSA`) once active quantum threat timelines tighten.
- **Hub Availability vs. Decentralization**: MIMI's single-hub-per-room design avoids Matrix-style distributed DAG split-brains and simplifies MLS epoch ordering, at the cost of hub availability dependence (though rooms can migrate or be self-hosted per provider domain).

## 4. Cross-Platform, Wasm & Android Implications

- **Rust Ecosystem**: Both `openmls` and `mls-rs` compile to native Rust, Android JNI/UniFFI, and `wasm32-unknown-unknown`. Tracking `draft-ietf-mls-pq-ciphersuites-09` cipher suite IDs (`0x0011` for immediate hybrid HNDL defense) avoids lock-in to proprietary pre-standard OIDs.

## 5. Concrete Relevance to `developing-today/code`

- **`id` Federated Group Messaging**: MIMI's hub-and-follower model over HTTPS+mTLS (or carried over Iroh `v1.7.0` QUIC streams for serverless/P2P rooms) is a cleaner, standards-track alternative to custom federation DAGs. Adopting MIMI's single-role-per-participant policy model maps cleanly onto `id` rooms and AuthZed/ReBAC checks.
- **PQ Hygiene**: Pairing `iroh v1.7.0`'s transport-layer `X25519MLKEM768` with MLS `0x0011` (`MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`) gives `id` end-to-end HNDL resistance at both transport and group-messaging layers.

## 6. Verification & Epistemic Notes

- **Verified Facts**: All IETF draft versions, publication dates (`draft-ietf-mls-pq-ciphersuites-09` on Dec 23, 2026; `draft-ietf-mimi-protocol-07` and `draft-ietf-mimi-content-10` on Nov 2, 2026; `draft-ietf-mimi-arch-03` and `draft-ietf-mimi-room-policy-04` on Jul 6, 2026), cipher suite IDs, and IETF 126 WG minutes are verified directly from IETF Datatracker.
- **Work-in-Progress Status**: All cited MIMI and PQ-MLS documents are IETF Internet-Drafts (not yet final RFCs) and remain subject to IESG revision.
