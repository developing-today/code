---
slug: loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id
title: "Comparing Loro 1.x (Shallow Snapshots & Movable Trees) vs. Automerge 3.5 (Keyhive & Subduction) for id"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-28"
related_items:
  - loro-1x-crdt-shallow-snapshots-fugue-movable-trees-and-time-travel-2026.md
  - automerge-prosemirror-rich-text-bridge.md
  - ../protocols-standards/keyhive-subduction-local-first-causal-e2ee.md
  - ../topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md
  - ../topics-concepts/crdts-vs-operational-transform.md
---

# Comparing `Loro 1.x` (Shallow Snapshots & Movable Trees) vs. `Automerge 3.5` (`Keyhive` & `Subduction`) for `id`

## 1. Executive Summary & Architectural Decision Framing

For `id`'s local-first vault, graph, and collaborative document layer, the choice between **Loro 1.x** and **Automerge 3.5** is no longer a debate over basic text CRDT correctness—both are Rust-native, MIT-licensed, WebAssembly-capable CRDT engines with full edit-history inspection. The real architectural fork lies in **data-model primitives vs. turnkey encrypted sync-and-auth**:

- **Loro 1.x** leads on **hierarchical data structures and storage hygiene**: it ships a first-class, cycle-free **Movable Tree CRDT** (Kleppmann et al.) for folder/outline hierarchies, **Fugue** maximal non-interleaving text, and **Shallow Snapshots** that truncate historical DAG baggage (reportedly cutting payload size by 70–90% while enabling hard PII redaction).
- **Automerge 3.5** leads on **end-to-end encrypted local-first sync and authorization**: Ink & Switch's emerging **`Keyhive`** (convergent capabilities + BeeKEM group key agreement) and **`Beelay` -> `Subduction`** sync layer—paired with the native Rust **`samod`** sync crate—aim to deliver trust-minimized, server-blind E2EE replication out of the box.

## 2. Core Data Model & Algorithmic Comparison

### 2.1 Loro 1.x: Movable Trees, Fugue & Shallow Snapshots

1. **Cycle-Free Movable Tree CRDT**: Based on Martin Kleppmann et al.'s _"A highly-available move operation for replicated trees"_, Loro models creation, deletion (moving under a trash sentinel), and reparenting uniformly as move operations ordered by globally comparable logical timestamps ([Loro Movable Tree Blog](https://loro.dev/blog/movable-tree); [Loro Tree Docs](https://loro.dev/docs/tutorial/tree)). When a remote move arrives out of causal order, Loro undoes newer conflicting moves using cached old-parent pointers, validates cycle safety, ignores any move that would form a cycle, and replays subsequent moves deterministically.
2. **Fugue Text CRDT**: Implements Weidner et al.'s Fugue algorithm (2023) for maximal non-interleaving, preventing concurrent typing at the same offset from interleaving character-by-character ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
3. **Shallow Snapshots (History Truncation & PII Redaction)**: By exporting a document at a chosen version frontier, Loro collapses prior operation history into a compact base state while preserving CRDT metadata required to merge _future_ concurrent edits after that frontier ([Loro Shallow Snapshots Docs](https://loro.dev/docs/concepts/shallow_snapshots)).

### 2.2 Automerge 3.5: Columnar RGA/Peritext, `samod`, `Keyhive` & `Subduction`

1. **Columnar Storage & Git-Like History**: Automerge 3.x stores operations in compressed columnar byte layouts (reporting up to 100x lower memory vs. Automerge 2) where every change is a content-addressed object with hash, parent dependencies, actor ID, and timestamp—enabling native fork, merge, and diff workflows.
2. **Rust-Native Sync (`samod`)**: The Rust crate `samod` replaces the Node-only `automerge-repo` backend for server/native Rust deployments (adopted in production by projects such as Topos Institute's CatColab v0.5 to reach a 100% Rust backend; [CatColab v0.5 Blog](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/)).
3. **Local-First Auth & E2EE (`Keyhive`, `BeeKEM`, `Beelay` -> `Subduction`)**: Ink & Switch co-designed [Keyhive](https://www.inkandswitch.com/project/keyhive/) as a foundational local-first authorization layer targeting tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/)). Keyhive combines:
   - **Convergent Capabilities ("concap")**: CRDT-backed delegation graphs supporting transitive groups (teams, user device proxies) without a central auth server.
   - **BeeKEM Group Key Agreement**: Tree-based Diffie-Hellman key agreement adapted for offline concurrency using "conflict keys" when concurrent path updates overlap ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
   - **Causal Encryption & Trust-Minimized Sync (`Beelay` -> `Subduction`)**: Sync relays authenticate Ed25519-signed, timestamp-windowed messages and exchange encrypted causal chunks without decrypting plaintext payloads.

## 3. Side-by-Side Architecture & Capability Matrix

| Capability                         | Loro 1.x                                                                        | Automerge 3.5 (`samod` / `Keyhive` / `Subduction`)                                |
| ---------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **Text CRDT**                      | Fugue (maximal non-interleaving) + rich spans                                   | RGA + Peritext anchored rich-text marks                                           |
| **Tree / Folder Hierarchy**        | Native cycle-free Movable Tree CRDT (Kleppmann et al.)                          | No native movable tree (requires custom LWW/parent-map emulation)                 |
| **History Compaction & Redaction** | Native Shallow Snapshots (frontier truncation + PII purge)                      | Full causal DAG retained; compaction/redaction requires new doc or epoch rotation |
| **WASM Bundle Size (2026)**        | ~1.5 MB gzipped (`loro-crdt` 1.20.0)                                            | ~1.15 MB gzipped (`automerge` 3.5.0)                                              |
| **Rust Backend Sync**              | Bring-your-own transport (`loro-websocket`, `loro-protocol`, `Iroh`, `p2panda`) | `samod` (Rust `automerge-repo` successor) + `Beelay`/`Subduction`                 |
| **Local-First E2EE & AuthZ**       | External / app-layer (e.g., pair with `Iroh` + MLS or custom capability layer)  | Co-designed `Keyhive` + `BeeKEM` (note: pre-audit research/beta code)             |
| **Editor Bindings**                | `loro-prosemirror`, `loro-codemirror` (pre-1.0)                                 | `@automerge/prosemirror` (beta), `@automerge/automerge-codemirror`                |

## 4. Sync Stack Maturity & Redaction Workflows

### 4.1 Wiring Loro over `Iroh` / `p2panda` vs. Automerge + `samod` / `Subduction`

- **Loro + `Iroh` / `p2panda`**: Loro intentionally decouples CRDT state from networking and identity. Pairing Loro with `Iroh` (QUIC hole-punching + BLAKE3 content-addressed blobs) or `p2panda-net` gives `id` clean modular control over peer discovery, NAT traversal, and transport encryption—at the cost of building and auditing group membership, key rotation, and capability revocation ourselves.
- **Automerge + `samod` / `Subduction`**: Provides a tighter vertical integration between document causal graphs and encrypted sync. However, Ink & Switch explicitly warns in the [Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/) that Keyhive's APIs are still unstable and **have not yet undergone an independent security audit**, and edge cases like concurrent mutual admin revocation and maliciously back-dated operations remain active design areas.

### 4.2 Shallow-Snapshot PII Redaction vs. Append-Only Causal Logs

In long-lived `id` vaults (10,000+ edits), accidentally pasting a secret, API token, or PII into a collaborative note creates a compliance hazard in append-only CRDTs:

- **Loro Shallow Snapshots**: Exporting a shallow snapshot at the current post-deletion frontier drops all pre-frontier operation payloads (removing the leaked secret from the serialized binary) while shrinking document size. **Critical Operational Boundary**: Any offline peer whose last synced frontier predates the shallow snapshot's base frontier cannot incrementally merge old ops across the truncation wall; it must re-sync from the shallow snapshot and replay/reconcile local post-divergence edits.
- **Automerge + Keyhive**: Retains full history inside a document; hard redaction requires minting a fresh replacement document (or rotating causal encryption boundaries and garbage-collecting old encrypted chunks on all relays).

## 5. Failure Modes & Operational Risks

1. **Movable Tree Re-Attachment Overhead**: In Loro's Kleppmann-based movable tree, receiving an out-of-order remote move with an older timestamp triggers undo/replay of newer moves and cycle checks; under pathological high-concurrency bursts on very large trees (100K+ nodes), replay cost can spike compared to flat maps.
2. **Shallow-Snapshot Epoch Splits**: If two offline `id` devices independently compact/truncate history at incompatible frontiers without a coordinated epoch barrier, they lose a common causal ancestor and require application-level conflict reconciliation.
3. **Keyhive Pre-Audit & Clock-Skew Risks**: Keyhive's replay-attack mitigation relies on timestamp validity windows (e.g., 5 minutes plus clock-skew estimation) and un-audited cryptographic code; deploying it for high-stakes secret vaults before a formal security audit violates fail-closed security standards.
4. **WASM Memory & Download Overhead**: Both Loro (~1.5 MB gzipped) and Automerge (~1.15 MB gzipped) exceed pure-JS Yjs (~29 KB) by ~40–50x, requiring Web Worker offloading and aggressive caching in browser apps.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Loro implements Kleppmann et al.'s cycle-free Movable Tree CRDT using globally ordered logical timestamps and cached old-parent pointers for fast undo/replay ([Loro Movable Tree Blog](https://loro.dev/blog/movable-tree)).
  - Loro 1.20.0 (~1.5 MB gzipped WASM) uses Fugue text merging and supports frontier checkout, fork, revert, and shallow snapshots; Automerge 3.5.0 (~1.15 MB gzipped WASM) uses RGA/Peritext with Git-like hash-linked change history ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
  - `samod` is a Rust crate providing Automerge document syncing in place of Node's `automerge-repo`, already deployed in CatColab v0.5 ([CatColab v0.5 Blog](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/)).
  - Keyhive uses convergent capabilities, BeeKEM group key agreement, and Ed25519-signed messages, and Ink & Switch explicitly notes the codebase has unstable APIs and has not yet completed a security audit ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
- **Vendor Claims (Requires Local Benchmarking)**:
  - Loro documentation claims **70–90% size reduction** from Shallow Snapshots on long-history documents ([Loro Shallow Snapshots Docs](https://loro.dev/docs/concepts/shallow_snapshots)).
  - Automerge 3.0 release notes claim up to **100x lower memory usage** vs. Automerge 2.
- **Speculation & Open Verification Items**:
  - Benchmarking a 10,000-edit `id` vault document through Loro shallow-snapshot PII purging (verifying zero residual plaintext bytes in the exported binary and measuring re-sync latency for lagging offline peers) remains an open empirical test before locking in `id`'s storage format.

## 7. Cross-Platform, Wasm & Android Implications

- **Rust Core Everywhere**: Both Loro and Automerge compile natively to Rust (`x86_64`, `aarch64` Linux/macOS/Android via UniFFI/JNI, iOS Swift bindings) and `wasm32-unknown-unknown`. On Android (16 KB ELF page alignment), linking a single native Rust CRDT crate avoids WebView WASM memory ceilings and gives deterministic background sync via WorkManager.
- **Mobile Storage Footprint**: Loro's Shallow Snapshots directly address mobile flash/RAM budgets where multi-year vault edit histories would otherwise bloat SQLite/blob caches on phones.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (Primary Recommendation — Hybrid / Phased Path)**: `id`'s vault directory trees, tag hierarchies, and redaction requirements map naturally to **Loro 1.x** (native Movable Tree + Shallow Snapshots) transported over `id`'s existing **`Iroh`** P2P/relay layer. Conversely, if `id` prioritizes turnkey server-blind group E2EE and Git-style document branching once `Keyhive`/`Subduction` complete a formal security audit, **Automerge 3.5 + `samod`** becomes the lower-maintenance vertical stack. Near-term, abstract `id-sync` behind a CRDT storage trait so Loro (for tree + redactable vaults) and Automerge (for branched rich-text specs) can be benchmarked cleanly on the same `Iroh` transport.
- **`Super`**: Knowledge bases with nested folders and outline blocks gain immediate cycle-free hierarchy semantics from Loro's Movable Tree without hand-rolling LWW cycle-breakers.
- **`Fleet`**: Distributed agent orchestration plans represented as hierarchical task trees can sync concurrently across `Fleet` nodes via Loro Movable Trees or `samod` Rust peers without a central SQL lock.
- **`Launchpad` & `Roc`**: `Launchpad` workspace manifests and `Roc` project trees benefit from compact shallow-snapshot distribution so newly joined devices bootstrap current state in milliseconds without replaying years of historical edits.

## 9. Related Catalog Entries

- [Loro 1.x CRDT: Shallow Snapshots, Fugue, Movable Trees & Time-Travel](loro-1x-crdt-shallow-snapshots-fugue-movable-trees-and-time-travel-2026.md)
- [`@automerge/prosemirror` & Loro Rich-Text Editor Bindings](automerge-prosemirror-rich-text-bridge.md)
- [Keyhive & Subduction Local-First Causal E2EE](../protocols-standards/keyhive-subduction-local-first-causal-e2ee.md)
- [Peritext & Rich-Text CRDT Concurrent Formatting](../topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md)
- [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)

## 10. Primary Citations

- [Loro Docs — Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)
- [Loro Docs — Movable Tree Tutorial](https://loro.dev/docs/tutorial/tree)
- [Movable Tree CRDTs and Loro's Implementation — Liang Zhao, Loro Blog (Jul 2024)](https://loro.dev/blog/movable-tree)
- [Keyhive Project Overview — Ink & Switch](https://www.inkandswitch.com/project/keyhive/)
- [Keyhive Lab Notebook (BeeKEM & Sync) — Ink & Switch](https://www.inkandswitch.com/keyhive/notebook/)
- [01 · Welcome to the Keyhive — Ink & Switch (Sep 2024)](https://www.inkandswitch.com/keyhive/notebook/01/)
- [CatColab v0.5: Sandpiper (`samod` Rust Backend) — Topos Institute (Mar 2026)](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/)
- [Yjs vs Automerge vs Loro: CRDT Libraries 2026 — PkgPulse (Apr 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
