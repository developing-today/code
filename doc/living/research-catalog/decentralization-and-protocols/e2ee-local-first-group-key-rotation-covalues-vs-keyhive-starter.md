# E2EE Local-First Group Key Rotation: Jazz CoValues vs. Keyhive / BeeKEM

- **Slug**: `e2ee-local-first-group-key-rotation-covalues-vs-keyhive-starter`
- **Category**: Local-First Cryptography, Group Key Agreement & Zero-Knowledge Sync
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [Jazz (`garden-co/jazz`): CoValues, `cojson` & E2EE Local-First CRDTs](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)
  - [Keyhive 0.6 (`keyhive_core 0.10.0`): Keyline Authority Graph, Causal Encryption, Canonical Codec & BeeKEM Benchmarks](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
  - [Ink & Switch BeeKEM, Keyhive & LivelyMerge (2026)](./ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
  - [OpenMLS 0.9 vs. Keyhive & Vodozemac for `id` Group Encryption (2026)](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
  - [Automerge Mask-Author, Repo 3.0, Subduction, Sedimentree & Go/Python Interop (2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)

## 1. Executive Summary

Both **Jazz (`garden-co/jazz`, `cojson`)** and **Ink & Switch's Keyhive (`@keyhive/keyhive v0.6.0`, `keyhive_core v0.10.0` + BeeKEM + Keyline)** solve the same hard local-first problem: end-to-end encrypted CRDT collaboration with dynamic membership, offline edits, and untrusted relays ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/), [Classic Jazz Code Review](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)). Yet they sit at opposite ends of the **simplicity vs. asymptotic scaling** spectrum:

1. **Key Rotation Scaling (`O(N)` vs. `O(log N)`)**: Jazz `Group` CoValues store a per-member sealed `readKey` (`O(N)` fan-out on rotation), making it fast and pragmatic for small teams (`10`–`100` members). Keyhive's **BeeKEM** uses a causal-order binary key tree inspired by MLS TreeKEM/Causal TreeKEM, scaling logarithmically (`O(log N)`, linear worst case under heavy concurrent conflicts) to thousands of members ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
2. **Concurrent Offline Admin Revocations**: Jazz resolves group-log updates via its signed CRDT transaction log on `Group` CoValues, whereas Keyhive `v0.6.0`'s standalone **Keyline** authority graph formalizes late-bound UCAN-inspired capabilities with explicit deterministic **dueling-admins** semantics (a principal can never revoke the branch it is standing on, and revoking an upstream edge "whiteouts" its downstream branch).
3. **Zero-Knowledge Cloudflare Relay Sync**: Jazz syncs via bidirectional `KnownStateMessage` / `NewContentMessage` frames over WebSockets (including Cloudflare Durable Objects), while Keyhive pairs with **Subduction + Sedimentree** (hash-zero strata + RIBLT membership reconciliation) over WebSocket, HTTP long-poll, or Iroh QUIC P2P.

## 2. History & Evolution

- **From Central-Order MLS to Causal CGKA**: IETF MLS (`RFC 9420` / TreeKEM) achieves `O(log N)` Continuous Group Key Agreement (CGKA) for up to ~50k members, but requires a central delivery service to impose a **total order** on commits. Weidner & Kleppmann's Decentralized CGKA (DCGKA) removed the central server at `O(N)` cost (~100 members), and Weidner's **Causal TreeKEM** introduced causal-order binary trees. Ink & Switch designed **BeeKEM** (standard X25519 + BLAKE3/ChaCha20) to bring `O(log N)` causal CGKA to local-first CRDTs ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
- **Jazz CoValues (`0.20.0` → Jazz v2, 2025–2026)**: Garden Computing built `cojson` around unified BLAKE3-addressed `CoValue` logs with Rust-compiled crypto backends (`cojson-core-wasm`, `napi-rs`, `cojson-core-rn`), shipping production-oriented TypeScript developer ergonomics with per-member sealed `readKey` rotation ([Classic Jazz Code Review](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)).
- **Keyhive `v0.6.0` (Nov 2026)**: Split out **Keyline** (`no_std`, Wasm-compatible, SQL/Datalog/DBSP-expressible authority graph), introduced **Causal Encryption** (`keyhive_content` envelopes carrying ancestor keys), replaced `bincode`/`serde` with canonical **`keyhive_codec`**, and replaced the DoS-prone "World Public" user with a two-principal **App Reader + App Fetcher** relay pattern ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).

## 3. Architecture, Mechanics & State Models

| Dimension                                    | Jazz (`cojson` `Group` CoValues)                                                                                           | Keyhive `v0.6.0` (BeeKEM + Keyline)                                                                                                                                                        |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Key Distribution Topology**                | Flat per-member sealed `readKey` (`keyUsed` on `PrivateTransaction`)                                                       | Binary key tree (**BeeKEM**): members at leaves, group secret at root, shared subtree secrets at internal nodes                                                                            |
| **Rotation Cost (`10` vs. `1,000` members)** | `O(N)` sealed encryptions per rotation; trivial at `10`, heavy at `1,000`                                                  | `O(log N)` path updates (`< 1 ms` sender update at `512` members in author benchmarks); linear worst case under massive concurrent conflicts                                               |
| **Forward Secrecy (FS) vs. PCS**             | Rotating `readKey` provides PCS for _future_ transactions; historical ciphertext stays readable by design for CRDT history | **Intentionally trades away FS** for CRDT history (`keyhive_content` causal ancestor keys) while preserving **PCS** on revocation                                                          |
| **Concurrent Offline Revocations**           | CRDT merge of signed `Group` transactions; revoked member retains old `readKey` for past ops, loses access after rotation  | **BeeKEM** sorts concurrently added leaves, blanks overlapping paths into **conflict cells** that self-heal on next update; **Keyline** enforces late-bound whiteout + dueling-admin rules |
| **Zero-Knowledge Relay Protocol**            | `KnownStateMessage` / `NewContentMessage` over WebSockets (Cloudflare DO reference)                                        | **Subduction + Sedimentree** (hash-zero strata diffing + RIBLT membership reconciliation) over WS, HTTP long-poll, or **Iroh QUIC**                                                        |
| **Cryptographic Primitives & Audit**         | BLAKE3 `co_z<hash>` IDs + Rust crypto (`cojson-core-wasm`/`napi-rs`); MIT                                                  | X25519 + ChaCha20 + BLAKE3 + canonical `keyhive_codec`; **pre-alpha / no third-party security audit yet**                                                                                  |

### 3.1 Concurrent Admin-Revocation & Conflict-Cell Healing

In offline-first groups, two admins (`A` and `B`) can simultaneously revoke each other or add/remove different members while partitioned:

- **BeeKEM Conflict Cells**: When two peers concurrently update overlapping tree paths (always sharing at least the root), BeeKEM sorts concurrently added leaves, blanks affected paths, and stores **conflict keys** at colliding internal nodes so both branches remain decryptable without a central server; the next member update resolves and compacts the conflict cell ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
- **Keyline Late-Bound Whiteout**: Rather than relying on arbitrary timestamp/hash tie-breakers, Keyline evaluates capabilities at invocation time—forbidding any principal from revoking the delegation branch it stands on and darkening downstream delegations ("whiteout") whenever an upstream edge is revoked.

## 4. Benchmarks, Trade-Offs & Failure Modes

- **Author-Published BeeKEM Benchmarks (`eprint.iacr.org/2026/1434`)**: Across group sizes `8`–`512`, BeeKEM sender updates stayed **`< 1 ms`** at `512` members (compared to `> 100 ms` for linear WKHB), and recipient updates ran ~10x faster than WKHB and OpenMLS; however, **new-member onboarding** costs scale with historical key/tree state ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).
- **Group-Log Replay Verification on Mobile/Wasm**: Both systems require verifying signed group membership logs on cold boot before trusting state. Jazz's flat `Group` log stays tiny for `< 100` members (`cojson-core-wasm`), whereas high-churn `1,000+`-member groups with frequent rotations accumulate significant signature/key-wrap replay cost unless compacted via snapshots or Sedimentree strata.
- **Metadata Leakage on Untrusted Relays**: Neither Jazz's `KnownStateMessage`/`NewContentMessage` relay nor Keyhive's Subduction/Sedimentree relay hides ciphertext sizes, sync timing, or group membership graph shape from the relay operator; padding (e.g., Padmé) and cover traffic are separate layers.
- **Audit & Maturity Gap**: Jazz targets immediate TypeScript/Web app productivity (early maturity), while Keyhive `v0.6.0` is explicitly **pre-alpha / research-grade** without an independent third-party cryptographic audit yet.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm & Browser (`Launchpad`, `id-web`)**: Keyhive's `Keyline` crate is `no_std`, Wasm-compatible, and `async`—enabling integration with non-extractable **WebCrypto** keys or hardware passkeys/PRF. Jazz ships `cojson-core-wasm` for browser crypto acceleration.
- **Android & Native Rust (`id`, `Fleet`)**: Rust-native crates (`keyhive_core`, `keyline`, `subduction_core`) compile cleanly to Linux, macOS, Windows, and Android (`cargo-ndk`) without embedding a JS runtime, whereas Jazz's primary SDK ergonomics are TypeScript-first (`jazz-tools`) with Rust crypto underneath (`napi-rs` / `cojson-core-rn`).

## 6. Evidence Classification

### Verified Facts

- BeeKEM is modeled on TreeKEM + Causal TreeKEM, requires only causal order (no central server), provides `O(log N)` performance (linear worst case), uses standard Diffie-Hellman (X25519) + BLAKE3, and resolves concurrent leaf additions by sorting leaves and blanking overlapping paths into conflict keys ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
- Jazz peers sync via bidirectional `KnownStateMessage` and `NewContentMessage` frames, with `Group` CoValues storing per-member sealed `readKey`s (`keyUsed` on `PrivateTransaction`) ([Classic Jazz Code Review](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)).
- Keyhive `v0.6.0` (`keyhive_core v0.10.0`) split out `no_std`/Wasm `Keyline`, added `keyhive_content` causal ancestor envelopes (trading away FS to keep CRDT history readable while preserving PCS), adopted canonical `keyhive_codec`, and replaced "World Public" with App Reader + App Fetcher ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).

### Vendor / Author Claims

- Keyhive authors report BeeKEM sender updates staying `< 1 ms` at `512` members (vs. WKHB `> 100 ms`) and recipient updates ~10x faster than WKHB/OpenMLS in `eprint.iacr.org/2026/1434`.

### Speculation & Open Questions

- Whether Jazz will introduce a tree-based CGKA mode for `> 1,000`-member groups or remain focused on `< 100`-member collaborative workspaces remains open.
- Production deployment of Keyhive/BeeKEM for high-sensitivity `id` vaults should wait for an independent third-party cryptographic audit or run behind a defense-in-depth transport/storage envelope.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` & `id-hosted` (Cloudflare Durable Objects)**: Use Jazz's `KnownStateMessage` / `NewContentMessage` pattern as a minimal zero-knowledge DO relay reference for small personal/household groups (`< 50` devices/members), while aligning `id`'s long-term capability and multi-device model with **Keyhive's user-as-device-group + `Keyline` SQL/DBSP authority graph** and **Subduction/Sedimentree** strata sync.
- **`Launchpad` & `Super`**: Expose `Keyline` via `no_std`/Wasm with non-extractable WebCrypto keys so `Launchpad` browser sessions never hold raw exportable group keys in JS memory, and map `Keyline`'s Datalog/SQL semantics onto `Super`'s policy views.
- **`Fleet` & `Roc`**: Keep server-side `Fleet` relays strictly `Relay`-only (App Fetcher Ed25519 authentication without decryption keys), and avoid coupling pure `Roc` app logic directly to CGKA state—pass decrypted, verified state snapshots across the host boundary.

## 8. Primary Citations

1. Ink & Switch, _Keyhive: Local-First Access Control (BeeKEM, Causal TreeKEM, Conflict Keys)_ (2025–2026): https://www.inkandswitch.com/keyhive/notebook/
2. Automerge Core Team, _This Month in Automerge: November '26 (Keyhive v0.6.0, Keyline, Causal Encryption, `keyhive_codec`, BeeKEM Benchmarks)_ (Nov 2026): https://automerge.org/blog/2026-november/
3. Codeline Repo Review, _Classic Jazz: The Local-First Database That Syncs Everywhere (`cojson`, `KnownStateMessage`/`NewContentMessage`)_ (Nov 22, 2025): https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database
