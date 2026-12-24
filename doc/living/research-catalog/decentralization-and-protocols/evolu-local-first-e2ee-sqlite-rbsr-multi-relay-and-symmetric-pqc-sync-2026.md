# Evolu (`evoluhq/evolu`, 2025–2026): Local-First E2EE SQLite, Range-Based Set Reconciliation, Multi-Relay & Symmetric Post-Quantum Sync

- **Slug**: `evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter.md`](./evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter.md), [`negentropy-rbsr-set-reconciliation-nip77-rust-2026.md`](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md), [`livestore-event-sourced-sqlite-local-first-cloudflare-2026.md`](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Evolu (`evoluhq/evolu`, **MIT-licensed**, ~1,900 GitHub stars in October 2026, running in production inside **Trezor Suite**) is a TypeScript local-first platform that stores app state in on-device **SQLite** (via WebAssembly in browsers and native SQLite in React Native) and synchronizes encrypted changes across **one or more zero-knowledge relays** ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison), [FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)). What makes Evolu architecturally distinctive in 2026 is the combination of four design choices rarely found together: (1) **always-on E2EE using 256-bit symmetric keys** (post-quantum-resistant with no public-key key exchange or signatures on synced rows), (2) **keys, not accounts** (mnemonic recovery + local passkey / iOS Keychain / Android Keystore), (3) **full queryable history** (time-travel over overwritten values), and (4) a **binary Range-Based Set Reconciliation (RBSR) sync protocol** so relays store zero per-client sync state and clients can freely bridge changes across multiple self-hosted or cloud relays ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).

## Architecture & Protocol Mechanics

1. **Local SQLite + Full History & Typed Queries**:
   - Every device holds a primary SQLite copy (encrypted on device) and merges incoming changes locally—no server decides write order or forces rollbacks.
   - Synced tables retain full change history (including overwritten values), enabling safe offline merges across arbitrary disconnect durations and time-travel queries ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).
2. **Stateless Multi-Relay Sync via Range-Based Set Reconciliation (RBSR)**:
   - Like Negentropy (see [`negentropy-rbsr-set-reconciliation-nip77-rust-2026.md`](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)), Evolu's binary protocol uses **RBSR** to detect missing changes between client and relay without requiring relays to track per-device sync cursors.
   - Apps can connect to **several relays simultaneously** (combining self-hosted and cloud relays), and clients themselves carry changes between relays—eliminating single-server lock-in ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).
3. **Always-On Symmetric E2EE & Device-Local Auth**:
   - Owners are identified by a local secret (restorable via mnemonic, protected on-device by Passkeys, iOS Keychain, or Android Keystore—no server accounts).
   - Synced payloads are encrypted and authenticated purely with **256-bit symmetric keys** that never cross public-key transport, making stored relay ciphertexts inherently post-quantum resistant ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).

## Design Trade-Offs & Failure Modes

| Dimension             | Evolu (MIT, RBSR + E2EE SQLite)                                                              | LiveStore (`0.4.0+` License Shift)                         | Jazz (CoValues)                       |
| :-------------------- | :------------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :------------------------------------ |
| Encryption & privacy  | Always-on 256-bit symmetric E2EE (zero-knowledge relays)                                     | Server/DO sees plaintext events by default                 | E2EE CoValues with group key rotation |
| License               | **MIT** (libraries + Evolu Relay)                                                            | Size-gated source-available tracked for `0.4.0+` (`#1511`) | Permissive / commercial cloud         |
| Sync topology         | Stateless RBSR across multiple independent relays                                            | Git-like push/pull to Cloudflare DO / Electric             | Sync mesh / Jazz Cloud                |
| Maturity & bus factor | Single lead maintainer; frequent breaking API changes since 2022; production in Trezor Suite | Beta, active multi-contributor team                        | Classic `0.20` -> v2 transition       |

### Key Failure Modes

- **API Churn & Single-Maintainer Risk**: Independent 2026 evaluation notes that while Evolu runs in production in Trezor Suite, it has one primary maintainer and has undergone many major breaking API revisions since 2022 ([FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
- **Per-Owner Sync & Missing Large-Scale Benchmarks**: Sync is scoped per owner without published throughput/storage benchmarks for very large multi-million-row histories, and full-history retention grows local and relay storage unless bounded ([FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
- **No Server-Side Partial Queries / Permissions**: Because relays are strictly zero-knowledge and cannot read payloads, server-side SQL filtering or fine-grained server-enforced row ACLs are impossible by design.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - MIT-licensed (libraries + Evolu Relay), ~1,900 GitHub stars (Oct 2026), used in production by Trezor Suite ([FAUN 2026 Review](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
  - Uses local SQLite (Wasm in browser, React Native on mobile), RBSR binary sync with stateless multi-relay support, full history, Passkey/Keychain/Keystore local auth, and 256-bit symmetric E2EE ([Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).
- **Claims Requiring Validation**:
  - Evolu publishes no large-dataset sync throughput or Wasm bundle-size benchmarks; measure directly on `id`-sized SQLite workloads before adopting.

## Cross-Platform, Wasm & Android Implications

- **Wasm**: Runs SQLite in browsers via WebAssembly with Passkey-protected local owner secrets.
- **Android & iOS**: Supported via React Native with Android Keystore / iOS Keychain protection for owner keys.

## Relevance to `developing-today/code`

- **Direct Architectural Sibling to `id`**: Evolu validates our exact thesis for `id`—combining **local SQLite**, **stateless RBSR**, **zero-knowledge multi-relay sync**, **MIT licensing**, and **device-held keys without accounts**—while highlighting the real trade-off between pure symmetric single-owner E2EE and multi-user collaborative ReBAC/MLS groups.
- **Next Action**: See comparative design starter [`evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter.md`](./evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter.md).

## Primary Sources

- [Evolu Local-First Comparison & Architecture Docs](https://www.evolu.dev/docs/comparison)
- [Evolu vs. SQLite-Sync (2026 Comparison) — FAUN.dev](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)
