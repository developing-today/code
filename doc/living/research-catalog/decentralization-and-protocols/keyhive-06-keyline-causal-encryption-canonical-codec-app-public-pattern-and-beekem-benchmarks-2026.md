# Keyhive 0.6 (`keyhive_core 0.10.0`): Keyline Authority Graph, Causal Encryption, Canonical Codec, App-Public Relay & BeeKEM Benchmarks

- **Research Lane:** Lane 2 — Decentralization & Protocols
- **Batch:** `lane2-b067` (`research-library-lane2-b067-v1`)
- **Verified Date:** 2026-12-24
- **Tracking Issue:** Refs #20785
- **Primary Sources:**
  - [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
  - [This Month in Automerge: September '26](https://automerge.org/blog/2026-september/)

## Executive Summary

In November 2026, Ink & Switch and the Automerge Core Team shipped **`@keyhive/keyhive v0.6.0`** (`keyhive_core v0.10.0`) alongside **`automerge-repo-keyhive v0.8.0-alpha.1`**, **`automerge-repo v3.0.0-alpha.1`**, and **`subduction_core v0.20.0`** ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)). Rather than incremental polish, `0.6.0` restructures Keyhive into modular cryptographic and authority crates—**Keyline**, **`keyhive_content`**, **`keyhive_codec`**, and hardened **BeeKEM**—that directly inform how `developing-today/code` (`id`, `super`, `fleet`, `launchpad`) can combine offline-first capabilities with ciphertext-only sync relays over Iroh/QUIC or WebSockets.

Key verified architectural changes:

1. **Keyline Authority Graph (`#230`, `#288`):** Split out of `keyhive_core` into a standalone `no_std`, Wasm-compatible, `async` crate with UCAN-inspired **late-bound capabilities**, clear SQL/Datalog/DBSP-implementable semantics, and explicit "dueling admins" resolution rules ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
2. **Causal Encryption (`keyhive_content`, `#313`, `#317`):** Every encrypted block envelope carries the decryption keys for its direct causal ancestors, enabling single-key historical onboarding for new members and post-compromise security upon rotation while explicitly foregoing forward secrecy ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
3. **Canonical Encoding (`keyhive_codec`, `#296`, `#299`, `#309`–`#311`):** Drops `bincode`/`serde` in favor of a canonical custom wire codec so no certificate has two valid byte representations (blocking hash-malleability revocation bypasses) and every KDF/signature carries an explicit domain context ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
4. **Removal of "World Public" User (`#284`) & Two-Principal "App-Public" Pattern:** Eliminates a sync-server DoS vector by replacing global public access with app-scoped **App Reader** (X25519 decryption key) + **App Fetcher** (Ed25519 `Relay` signing key) principals ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
5. **BeeKEM vs. OpenMLS Benchmarks (`eprint.iacr.org/2026/1434`):** Author-published benchmarks across group sizes 8–512 report BeeKEM sender updates staying `< 1 ms` at 512 members (vs. WKHB `> 100 ms`) and recipient updates ~10x faster than both WKHB and OpenMLS, at the cost of a heavier one-off join cost for new members on large groups ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

## 1. Keyline: Late-Bound Authority Graph & "Dueling Admins" Semantics

Previously embedded inside `keyhive_core`, **Keyline** is now a standalone crate mirroring BeeKEM's modularity ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)). Its core consists of two signed certificate types (**delegations** and **revocations**), keys as graph nodes (documents, collections, teams, users-as-device-groups, and relays), and four totally ordered, strictly attenuating access levels (`Relay` < `Read` < `Edit` < `Admin`):

- **Late Binding (UCAN-Inspired):** Capabilities are bound at invocation/evaluation time rather than eagerly at delegation time. Revoking an upstream edge darkens its downstream branch ("whiteout"), and a subsequent fresh grant upstream relights the branch without deleting historical CRDT ops ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
- **Explicit Dueling Admins Rule:** Keyline replaces Keyhive's prior arbitrary tie-breaker (seniority -> causal depth -> hash) with deterministic rules: a principal can **never** revoke the branch it is standing on, and when two peers concurrently revoke each other, **both revocations stand**. Below the root role, operators recover by rotating the role; a duel inside the root role cannot be undone, so root membership must stay minimal ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
- **Backend & Wasm Ergonomics:** Keyline is `no_std`, compiles to Wasm, exposes an `async` interface (supporting WebCrypto non-extractable keys or hardware keys), and has formal evaluation semantics expressible in **SQL, Datalog, or DBSP**—making database-backed sync-server authorization viable alongside in-memory clients ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

## 2. Causal Encryption (`keyhive_content`), Canonical Codec & Revocation Whiteouts

Unlike chat protocols (Signal / MLS) where late joiners only read messages sent after joining, CRDT documents form a causal DAG where every edit depends on prior ops—any gap prevents rendering the document ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

- **Envelope Mechanics:** In `keyhive_content` (`tryEncrypt` / `tryCausalDecrypt` across Rust and Wasm/JS), each encrypted chunk is wrapped in an envelope (`#322`) with a checked nonce (`#297`) containing both its content and the symmetric keys of its direct causal predecessors; validation enforces that listed ancestor keys actually decrypt their referenced blocks (`#323`) ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
- **Explicit Security Trade-Off:** Keyhive **intentionally gives up forward secrecy** (past history must remain readable to authorized members) in order to preserve **post-compromise security** (revoking a member rotates the BeeKEM group key so future chunks are unreadable to them). Combined with Automerge's author masking (`Automerge.maskAuthor(doc, author, heads)` / `revealAuthor`, `#1581`, `#1595`), replicas hide post-revocation edits from a write frontier without mutating or breaking the CRDT hash graph ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
- **Canonical Codec (`keyhive_codec`):** Dropping `bincode`/`serde` ensures every signed object has a single canonical byte encoding—blocking malleability attacks where a peer re-encodes a delegated certificate under a second hash to evade a revocation—and binds explicit domain-separation contexts to every KDF and signature ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

## 3. Replacing "World Public" with the Two-Principal App-Public Pattern

Keyhive `0.6.0` removed the special-cased "World Public" member (`#284`), removing `setPublicAccess` / `getPublicAccess` from `automerge-repo-keyhive v0.8.0-alpha.1` because any client could impersonate the global user and scrape every public document from a sync server (DoS vector) ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

The replacement pattern uses two ordinary principals bundled into an application:

1. **App Reader (X25519 decryption secret key only):** Granted `Read` on opt-in public documents; shipped in the app binary so users can decrypt without holding any signing key to alter content or membership.
2. **App Fetcher (Ed25519 signing key only):** Granted `Relay` by App Reader; shipped in the app so clients can authenticate to sync servers to pull ciphertext scoped strictly to that app's public documents, while sync servers remain ciphertext-only ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

## 4. BeeKEM Benchmarks, Subduction/Iroh Sync & Honest Caveats

| Dimension                                     | Verified State / Author-Reported Data (Nov 2026)                                                                                                                                                                                                                                                               | Source & Confidence                                                                                                                      |
| :-------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------- |
| **BeeKEM Cryptography**                       | Standard X25519 + ChaCha20; concurrent offline updates create conflict cells in the key tree that heal automatically on subsequent updates without a central delivery service.                                                                                                                                 | Verified design ([Automerge Nov '26](https://automerge.org/blog/2026-november/))                                                         |
| **BeeKEM vs. OpenMLS / WKHB (8–512 members)** | Author benchmarks (`eprint.iacr.org/2026/1434`): sender update stays `< 1 ms` at 512 members (WKHB `> 100 ms`); recipient update ~10x faster than WKHB and OpenMLS; **new-member join is slower** on large groups (one-off per join).                                                                          | Author/paper benchmark ([Automerge Nov '26](https://automerge.org/blog/2026-november/))                                                  |
| **Subduction + Sedimentree Sync**             | `subduction_core v0.20.0` splits commit DAGs into deterministic hash-zero strata so ciphertext-only relays diff via stratum hashes; membership ops use RIBLT set reconciliation; upstream-only subscriptions (`#298`), relay wait-for-upstream (`#334`), and `subduction_hyper` (Axum/Hyper mountable server). | Verified release ([Automerge Sep '26](https://automerge.org/blog/2026-september/), [Nov '26](https://automerge.org/blog/2026-november/)) |
| **Shipped Transports**                        | WebSocket, HTTP long-poll, and **Iroh (QUIC direct P2P)**.                                                                                                                                                                                                                                                     | Verified ([Automerge Nov '26](https://automerge.org/blog/2026-november/))                                                                |
| **Production Readiness & Audit Status**       | **Pre-alpha / research-grade.** No independent third-party security audit has been completed yet; relays still observe metadata (sizes, timing, group membership graph shape); key loss = data loss unless paired with pluggable recovery.                                                                     | Verified caveat ([Automerge Nov '26](https://automerge.org/blog/2026-november/))                                                         |

## 5. Concrete Relevance to `developing-today/code` (`id`, `super`, `fleet`, `launchpad`)

1. **`id` Multi-Device & Zero-Custody Sync:** Keyhive's model of a user as a **group of device keys** (one delegation adds a laptop; revoking one leaf kills a lost phone) plus `Relay`-only sync servers maps cleanly to `id`'s local-first identity goals—and `subduction_hyper` lets us mount a dumb ciphertext relay inside an existing Rust/Axum service alongside Iroh/QUIC direct P2P sync.
2. **DBSP / SQL Authorization Alignment (`id` / `super`):** Keyline's explicit compatibility with SQL/Datalog/DBSP evaluation and `no_std` + Wasm compilation makes it a strong candidate for bridging offline capability graphs with server-side ReBAC/AuthZ stores.
3. **Production Gate:** Because Keyhive `0.6.0` is explicitly **unaudited pre-alpha** and `subduction_keyhive` still lags on `keyhive_core v0.7.0` (`#323`), treat Keyhive as a prototyping/experimental E2EE layer in `id` until `subduction_keyhive` catches up to `keyhive_core 0.10.0+` and an independent cryptographic audit is published.
4. **App-Public Pattern for Catalogs & Shared Templates:** If `launchpad` or ROC Arcade distributes signed public catalogs over ciphertext relays, adopt the two-principal **App Reader + App Fetcher** delegation pattern rather than a single global public key.

## Related Catalog Entries

- [Automerge Mask-Author, Repo 3.0, Subduction, Sedimentree & Go/Python Interop 2026](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)
- [Keyhive 0.6 Relay Access and Automerge Repo 3 for id Sync (Starter)](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md)
- [OpenMLS 0.9 vs. Keyhive and Vodozemac for id Group Encryption 2026](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
- [Meadowcap Capabilities vs. Keyhive and UCAN for id](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
- [UCAN 1.0 Delegation vs. Meadowcap and NATS JWT for id and fleet](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
