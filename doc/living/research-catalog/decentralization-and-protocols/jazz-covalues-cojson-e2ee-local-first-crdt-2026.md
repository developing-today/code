# Jazz (`garden-co/jazz`, CoValues & `cojson`, 2025–2026): End-to-End Encrypted Local-First CRDTs with Role-Based Groups and Cloudflare Durable Objects Sync

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [E2EE Local-First Group Key Rotation: Jazz CoValues vs. Keyhive/BeeKEM (Starter)](./e2ee-local-first-group-key-rotation-covalues-vs-keyhive-starter.md)
  - [Local-First CRDT Tombstone Compaction & Schema Evolution](../topics-concepts/local-first-crdt-tombstone-compaction-schema-evolution.md)
  - [Yjs v14 / Yrs vs. Loro & Automerge (2026)](../software-tools/yjs-v14-yrs-y-crdt-vs-loro-automerge-2026.md)

## 1. Executive Summary & Scope

**Jazz** (MIT-licensed, by Garden Computing) is a local-first distributed database and sync framework that unifies three problems typically solved by separate libraries—**CRDT conflict resolution (`cojson`)**, **cryptographic role-based permissions (`Group` CoValues)**, and **end-to-end encryption (sealed per-member read keys)**—into a single composable primitive called a **CoValue**. Across 2025–2026, Garden Computing transitioned from Classic Jazz (`0.20.0`, full native crypto) to **Jazz v2**, pairing Zod-like TypeScript schemas (`jazz-tools`) with Rust-compiled crypto backends (`cojson-core-wasm`, `napi-rs`, `cojson-core-rn`), IndexedDB/SQLite local persistence, and self-hostable WebSocket sync servers (including a **Cloudflare Durable Objects** reference deployment).

## 2. Architecture & Design Mechanics

- **CoValues & Deterministic BLAKE3 IDs**: Everything in Jazz—maps (`CoMap`), lists (`CoList`), append-only feeds (`CoFeed`), plain/rich text (`CoPlainText`/`CoRichText`), binary streams, vectors (`CoVector`), user `Account`s, and `Group`s—is a **CoValue**. Each CoValue has an immutable `CoValueHeader` declaring its type and owning permission ruleset; its globally unique `CoID` (`co_z<hash>`) is deterministically derived by hashing the header with **BLAKE3**, allowing offline peers to derive identical IDs without coordination.
- **Signed Transaction Logs & Verified State**: Every mutation is appended to a signed transaction log. Before applying incoming ops, `LocalNode` replays the owning `Group`'s transaction log to verify whether the signer held an authorized role (`reader`, `writer`, `manager`, `admin`, or `writeOnly`—which lets a peer submit encrypted telemetry/forms that only admins can read back) at that point in causal history; unauthorized writes are silently dropped.
- **End-to-End Encryption & Key Rotation**: Groups store an encrypted `readKey` per member (`keyUsed` on `PrivateTransaction`). When a member is revoked, an admin rotates the group's `readKey`: historical ciphertext remains readable to previously authorized peers, while all subsequent writes are encrypted under the new key and unreadable to the revoked member.
- **Sync & Schema Evolution**: `LocalNode` coordinates a `Map<RawCoID, CoValueCore>`, a `SyncManager` exchanging `KnownStateMessage` and `NewContentMessage` frames over WebSockets, optional garbage collection, and load-time schema migrations (`jazz-tools`) plus `.resolved()` eager-loading graphs (`$isLoaded` / `MaybeLoaded<T>`) to prevent waterfall fetches.

## 3. History & 2025–2026 Evolution

- **2024–2025 (Classic Jazz `0.19`–`0.20.0`)**: Established `cojson`, `jazz-tools`, `0.20.0` full native crypto (moving hot crypto operations out of pure JS into Rust crates), and React/Svelte/React Native adapters.
- **Late 2025–2026 (Jazz v2 Transition)**: Garden Computing archived Classic Jazz in favor of **Jazz v2** (`garden-co/jazz`), expanding the CoValue suite (`CoVector`, inbox, webhooks), documenting self-hosting via `jazz-run` and `examples/durable-object` on Cloudflare Durable Objects, and stabilizing the v2 API surface (with ecosystem trackers in late 2026 still noting rapid iteration/early-stage maturity).

## 4. Design Trade-Offs & Failure Modes

| Dimension                           | Strength                                                                                       | Trade-Off / Failure Mode                                                                                                                                          |
| :---------------------------------- | :--------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Unified CRDT + E2EE + RBAC**      | Eliminates the "CRDT without auth/encryption" gap; sync relays stay zero-knowledge             | Tighter coupling to Jazz's `cojson` wire format than standalone CRDTs (Automerge/Loro/Yjs); migrating data out requires exporting through a decrypted `LocalNode` |
| **Multi-Platform Rust Crypto**      | Fast BLAKE3 + authenticated encryption via `cojson-core-wasm`, `napi-rs`, and `cojson-core-rn` | Maintaining three crypto bindings (Wasm + Node N-API + React Native) increases packaging/build complexity                                                         |
| **Replay-Verified Group Logs**      | Prevents spoofed writes even over untrusted relays                                             | Very long permission histories or high-churn groups increase initial verification cost; concurrent admin revocations require careful causal tie-breaking          |
| **Clock-Drift & Large API Surface** | Pragmatic LWW/causal ordering + rich primitives (`CoMap`/`CoList`/`CoVector`/etc.)             | Code reviews (Nov 2025) noted experimental clock-drift handling with first-sample bias and a large, still-maturing docs/API surface                               |
| **WebSocket Star-Topology Sync**    | Trivial deployment on Cloudflare Durable Objects or `jazz-run`                                 | Not a pure serverless P2P/QUIC mesh (unlike Iroh/Willow); relies on WebSocket sync peers/relays for NAT traversal                                                 |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources & Code Audits)**:
  - BLAKE3 `co_z<hash>` deterministic IDs, `RawCoMap`/`RawCoList` CRDTs, `reader`/`writer`/`manager`/`admin`/`writeOnly` roles, sealed per-member `readKey` rotation, `cojson-core-wasm`/`napi-rs`/`cojson-core-rn` Rust crypto split, `KnownStateMessage`/`NewContentMessage` sync protocol, and `examples/durable-object` Cloudflare Durable Objects support are directly verified in code-level repository reviews ([Classic Jazz Review, Nov 2025](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database), [Jazz v2 Review, Nov 2025](https://www.codeline.co/repo-bookmarks/repo-review/2025/jazz-distributed-database-that-syncs)).
  - Classic Jazz `0.20.0` introduced full native crypto ([classic.jazz.tools History](https://classic.jazz.tools/docs/vanilla/key-features/history)).
- **Community / Ecosystem Observations**:
  - Third-party local-first comparison matrices in late 2026 list Jazz as MIT-licensed and best for greenfield TypeScript apps while flagging alpha/early maturity ([xNet compare.ts, Nov 2026](https://github.com/crs48/xNet/blob/main/site/src/data/compare.ts)).
- **Speculation / Open Questions**:
  - Whether Jazz will adopt MLS/BeeKEM-style tree key agreement for large (>1,000-member) groups instead of per-member sealed `readKey` fan-out.

## 6. Cross-Platform, Wasm & Android Implications

- **Browser & Cloudflare Workers**: Native fit—`cojson-core-wasm` runs inside browsers and Workers, and Cloudflare Durable Objects can serve as a zero-knowledge encrypted sync relay (`examples/durable-object`) without ever seeing plaintext keys.
- **Android / Mobile**: Supported in React Native via `cojson-core-rn` (Rust crate), though pure-Rust/Kotlin Android apps outside React Native would need direct Rust `cojson` bindings rather than `jazz-tools` (TypeScript-first).

## 7. Relevance to `developing-today/code` (`id`, `Super`, `Launchpad`, Cloudflare)

- **`writeOnly` Role & BLAKE3 CoIDs for `id`**: Jazz's `writeOnly` group role (letting untrusted/edge peers append encrypted records that only admins can read) and deterministic BLAKE3 header-derived IDs are clean, zero-dependency design patterns worth studying for `id` encrypted blobs and telemetry.
- **Cloudflare Durable Objects Zero-Knowledge Relay**: Mirrors `developing-today/code`'s Cloudflare stack (`id-hosted` client-encrypted blobs)—demonstrating how a Durable Object can relay `KnownStateMessage`/`NewContentMessage` diffs without holding decryption keys.
- **Rust-First Trade-Off**: Because `jazz-tools` is TypeScript-first, `developing-today/code`'s Rust-centric `id`/`Super` core is better served by Rust-native CRDTs (`automerge`/`loro`) + `iroh` + `Keyhive`/Biscuit, while Jazz is a strong reference for browser/TS frontends.

## 8. Primary Citations

1. [Jazz (`garden-co/jazz`) Architecture Code Review (Nov 2025)](https://www.codeline.co/repo-bookmarks/repo-review/2025/jazz-distributed-database-that-syncs)
2. [Classic Jazz (`cojson` & Crypto Layer) Code Review (Nov 2025)](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)
3. [Classic Jazz Docs — History & `0.20.0` Native Crypto](https://classic.jazz.tools/docs/vanilla/key-features/history)
4. [xNet Local-First Comparison Matrix (Nov 2026)](https://github.com/crs48/xNet/blob/main/site/src/data/compare.ts)
