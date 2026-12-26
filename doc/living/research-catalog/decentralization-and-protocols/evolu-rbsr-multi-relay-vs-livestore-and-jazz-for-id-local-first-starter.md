# Evolu (RBSR + Multi-Relay Symmetric E2EE SQLite) vs. LiveStore & Jazz for `id`

- **Slug**: `evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [Evolu (`evoluhq/evolu`, 2025–2026) Deep Dive](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
  - [Negentropy RBSR Set Reconciliation (`NIP-77`, Rust, 2026)](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)
  - [LiveStore Event-Sourced SQLite Local-First on Cloudflare (2026)](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Comparing **Evolu** (`evoluhq/evolu`, MIT-licensed, production in Trezor Suite and Linky), **LiveStore** (event-sourced dual-SQLite with Cloudflare Durable Objects / Electric sync and a `0.4.0+` licensing transition), and **Jazz** (E2EE CoValues with group key rotation) clarifies the exact sync and encryption trade-offs facing `id` ([Evolu Home](https://www.evolu.dev/), [Evolu Comparison Docs](https://www.evolu.dev/docs/comparison), [FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)). Evolu's core pattern—**local SQLite + binary Range-Based Set Reconciliation (RBSR) + stateless multi-relay + 256-bit symmetric E2EE without server accounts**—is the closest philosophical match to `id` for personal and multi-device sync, while multi-user collaborative spaces still require layering MLS/Keyhive group key management on top rather than stretching Evolu's single-owner symmetric model.

## 2. Architectural Comparison (`Evolu` vs. `LiveStore` vs. `Jazz` vs. `id`)

| Dimension                   | Evolu (`evoluhq/evolu`)                                                                                              | LiveStore (`0.4.0+`)                             | Jazz (`CoValues`)                             | `id` Target Synthesis                                                    |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------- | :-------------------------------------------- | :----------------------------------------------------------------------- |
| **Local Storage**           | On-device SQLite (Wasm browser, native RN) with full queryable history                                               | Dual-SQLite event log + materialized state       | CoValue CRDT graph                            | Local SQLite/redb + content-addressed blobs                              |
| **Sync Protocol**           | Binary **RBSR** (stateless relays, zero per-client cursors)                                                          | Git-like push/pull to Cloudflare DO / Electric   | Sync mesh / Jazz Cloud                        | **Negentropy-style 1D RBSR** over `(updated_at, blake3_id)` + Iroh blobs |
| **Multi-Relay Portability** | Native multi-relay; clients bridge changes across relays ([Evolu Comparison](https://www.evolu.dev/docs/comparison)) | Single authoritative sync backend per store      | Managed Jazz Cloud or self-hosted sync server | Multi-relay (Cloudflare Worker/DO + homelab `Super` + Iroh P2P)          |
| **Encryption & PQC**        | Always-on **256-bit symmetric E2EE** (no public-key exchange or sigs; PQC-resistant)                                 | Plaintext events on server/DO by default         | E2EE CoValues with group key rotation         | 256-bit symmetric for personal vaults; PQ-MLS/Keyhive for shared spaces  |
| **Identity Model**          | Keys, not accounts (mnemonic + Passkey / Keychain / Keystore)                                                        | App-defined auth / server sessions               | Cryptographic accounts & groups               | Device-local keys + Passkey/Keystore + delegated capabilities            |
| **License & Governance**    | **MIT** (client + Evolu Relay); single lead maintainer                                                               | Size-gated source-available tracked for `0.4.0+` | Permissive client / commercial cloud          | Permissive open-source core (`id` / `Super`)                             |

## 3. Answering the Three Core `id` Design Questions

### 3.1 Evolu RBSR vs. Negentropy 1D RBSR over `(updated_at, blake3_id)`

- **Shared Core Principle**: Both Evolu's binary RBSR protocol and Negentropy (`NIP-77`) partition sorted timestamp+ID keyspaces into recursive fingerprint ranges so two peers discover missing items in `O(log N)` round trips with **zero per-client cursor state** on the relay ([Evolu Comparison](https://www.evolu.dev/docs/comparison), [Negentropy RBSR](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)).
- **Trade-Off**: Evolu's RBSR is tightly coupled to its TypeScript/SQLite CRDT message table schema, whereas implementing a clean Rust Negentropy-style 1D RBSR over `(hlc_timestamp, blake3_id)` lets `id` reuse one stateless reconciliation engine across SQLite metadata, Cloudflare Workers/DO relays, and Iroh QUIC streams with predictable 1–3 RTT convergence when deltas are small.

### 3.2 Full-History SQLite Growth & Compaction Strategy

- **Unbounded History Risk**: Evolu intentionally retains every overwritten value in synced tables so devices offline for months merge safely and support time-travel queries ([Evolu Comparison](https://www.evolu.dev/docs/comparison)). Over 100K+ edits (especially text or telemetry writes), retaining every historical row without checkpoints inflates both local SQLite size and relay storage, and Evolu publishes no large-dataset compaction benchmarks ([FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
- **`id` Mitigation**: Keep full history for compact structured records (identity, contacts, bookmarks, settings), but enforce **epochal snapshot compaction + retention horizons** for high-churn tables and offload large binary payloads to content-addressed `iroh-blobs` rather than inline SQLite change rows.

### 3.3 Combining Symmetric Per-Owner E2EE with Multi-User Spaces

- **Why Pure Symmetric Breaks Down for Teams**: Evolu's post-quantum advantage comes from never transmitting its 256-bit symmetric owner keys over public-key cryptography and omitting digital signatures ([Evolu Comparison](https://www.evolu.dev/docs/comparison)). That is ideal for single-owner multi-device vaults (e.g., Trezor Suite), where every device is trusted equally, but cannot support member revocation or untrusted-peer attribution in shared multi-user spaces.
- **Hybrid Two-Tier Keying for `id`**: Use Evolu-style **256-bit symmetric keys** (Passkey/Keystore-wrapped) for personal single-owner namespaces (zero PQC key-exchange overhead, tiny ciphertexts), and switch to **PQ-MLS (`0x0011`) or Keyhive** only for explicitly shared multi-user spaces where revocation and per-author provenance are required.

## 4. Trade-Offs, Failure Modes & Cross-Platform Implications

- **Zero-Knowledge Relay Limits**: Because relays cannot read payloads, server-side SQL filtering, full-text search, and server-enforced row-level ACLs are impossible by design—every authorized device must sync the owner/space's encrypted change set locally.
- **API Churn & Bus Factor**: Independent 2026 review notes Evolu has one primary maintainer and frequent breaking API revisions since 2022 despite production use in Trezor Suite and Linky ([Evolu Home](https://www.evolu.dev/), [FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)). Adopt Evolu's _architectural patterns_ (RBSR, multi-relay, Passkey/Keystore local auth, MIT relay simplicity) rather than taking a hard dependency on its TypeScript runtime.
- **Wasm & Android**: Browser clients run SQLite over Wasm with Passkey-protected owner secrets; Android/iOS use native SQLite with Android Keystore / iOS Keychain. In `id`, compiling the RBSR + AEAD core in Rust for both `wasm32` (`Launchpad`) and Android JNI/UniFFI avoids duplicating TypeScript sync logic.

## 5. Epistemic Classification

- **Verified Facts**: Evolu is MIT-licensed (libraries + Evolu Relay), uses on-device SQLite (Wasm/React Native), full history, binary RBSR with stateless multi-relay support, Passkey/Keychain/Keystore local auth, and always-on 256-bit symmetric E2EE with no public-key exchange or signatures; production users listed on `evolu.dev` include Trezor Suite and Linky ([Evolu Home](https://www.evolu.dev/), [Evolu Comparison](https://www.evolu.dev/docs/comparison)). Single-maintainer bus factor and API churn since 2022 are reported in independent 2026 analysis ([FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
- **Vendor Claims**: Evolu's comparison page frames its strict criteria ("Works offline", "Full history", "No single server", "Always-on E2EE", "PQC", "Keys, not accounts", "Open source") as disqualifying most competing sync engines as merely "offline-first" or "marketed as local-first" ([Evolu Comparison](https://www.evolu.dev/docs/comparison)).
- **Speculation / Forward Design**: Pairing a Rust Negentropy-style 1D RBSR engine with two-tier encryption (256-bit symmetric for personal vaults; PQ-MLS/Keyhive for shared spaces) should give `id` Evolu's multi-relay zero-knowledge resilience without sacrificing multi-user revocation or bounded storage.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **`id`**: Standardize on stateless multi-relay RBSR over `(hlc_timestamp, blake3_id)` with 256-bit symmetric E2EE for personal vaults and PQ-MLS/Keyhive for shared spaces, keeping device keys in Passkeys / Android Keystore / iOS Keychain.
- **`Super`**: Run a lightweight, zero-knowledge RBSR relay alongside Cloudflare Workers/DO so users can point `id` at both their homelab `Super` node and cloud relays simultaneously with clients bridging deltas between them.
- **`Launchpad` & `Roc`**: Keep pure-Roc app state projections reading from the local SQLite/Wasm mirror so UI remains instant and offline-capable without coupling Roc code to relay wire protocols.
- **`Fleet`**: Add synthetic 100K-edit SQLite growth and multi-relay RBSR convergence benchmarks to `Fleet` CI to tune epochal snapshot compaction before production rollout.

## 7. Primary Citations

- [Evolu Official Homepage (Architecture & Production Users: Trezor Suite, Linky)](https://www.evolu.dev/)
- [Evolu Local-First Comparison & Protocol Criteria](https://www.evolu.dev/docs/comparison)
- [Evolu vs. SQLite-Sync (2026 Independent Review) — FAUN.dev](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)
- [LiveStore (`0.4.0`) Technology Comparison Docs](https://pr-1486-34cb51c--livestore-docs-dev.netlify.app/overview/technology-comparison)
