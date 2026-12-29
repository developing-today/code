# Automerge `maskAuthor` & `automerge-repo v3.0` Subduction for `id` and `Super`

- **Slug**: `automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Parent Research**: [Automerge `maskAuthor`, `automerge-repo v3.0` on Subduction/Sedimentree, and Go/Python Interop (Late 2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)
- **Related Items**:
  - [Automerge Hexane v1, redb, Subduction vs. Loro 1.20](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
  - [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Late 2026 transformed Automerge from a single-library CRDT with bespoke WebSocket sync into a layered, ciphertext-opaque sync architecture: **`Automerge.maskAuthor(doc, author, heads)`** (`#1581`, partial write-frontier masking `#1595`) lets replicas locally white out post-revocation or untrusted agent edits without mutating causal history, while **`automerge-repo v3.0`** replaces its legacy scheduler with a pluggable **Sedimentree / Subduction** backend (`SubductionBackend`), loose commits with deferred compaction, parallel single-read document loading, 32-byte document IDs, and `subduction_hyper` for direct embedding inside Rust `axum` servers ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/), [Automerge Concepts](https://automerge.org/docs/reference/concepts/), [Automerge Repositories](https://automerge.org/docs/reference/repositories/)). For `id` and `Super`, this creates a high-leverage path to mount a ciphertext-only Sedimentree relay inside `Super`'s Rust `axum` stack and use `maskAuthor` for AI-agent edit staging—provided we account for `v3.0` alpha status and Keyhive's unaudited crypto.

## 2. Architecture & Protocol Mechanics

### 2.1 `maskAuthor` Write-Frontier Semantics

- **Non-Destructive Whiteout**: `Automerge.maskAuthor(doc, author, heads)` hides every operation authored by `author` causally after the specified `heads` write frontier, while `revealAuthor(doc, author)` restores visibility ([November '26](https://automerge.org/blog/2026-november/)).
- **Partial Write Frontiers (`#1595`)**: Replicas can evaluate a mask even when they have not yet received every head in a multi-branch frontier, avoiding rendering stalls during partitioned offline merges.
- **Index-Backed Reads**: Masked queries read Automerge's internal indexes instead of performing full-document scans, skip reindexing on load when a mask hides nothing, and are property-tested so incremental patches match hydrated snapshots under every mask ([November '26](https://automerge.org/blog/2026-november/)).

### 2.2 `automerge-repo v3.0` on Subduction & Sedimentree

- **Repo / Backend Split**: `Repo` owns `repo.id` (an unauthenticated instance UUID distinguishing browser tabs) and maps document IDs to `DocHandle`s (`repo.query()`, `repo.find()`, `handle.sub(...)` sub-handles, `defineDocType` for non-Automerge CRDTs). Network authentication (`backend.peerId` via Ed25519 verifying key), storage (`StorageAdapter` with compare-and-swap coordination), and sync live in `SubductionBackend` ([Repositories](https://automerge.org/docs/reference/repositories/), [Concepts](https://automerge.org/docs/reference/concepts/)).
- **Sedimentree Hash-Zero Strata**: Sedimentree partitions the commit graph wherever a commit hash ends in trailing zero bits (`…0`, `…00`, `…000`). Every peer cuts at identical boundaries without coordination; old history settles into large compacted strata while recent edits remain small loose commits. Because each chunk is compressed and encrypted independently, relays reconcile documents by comparing a handful of stratum hashes without plaintext access ([November '26](https://automerge.org/blog/2026-november/)).
- **Relay Hardening (`subduction_core v0.20.0`+)**: Upstream-only subscription propagation (`#298`) stops hubs from fanning subscriptions out to every connected client; fragment-boundary sync fixes (`#325`, `#326`) prevent peers from skipping commits near stratum cuts; and `subduction_hyper` embeds Subduction directly into Rust `hyper`/`axum` handlers alongside WebSocket, HTTP long-poll, and Iroh/QUIC transports ([November '26](https://automerge.org/blog/2026-november/)).

## 3. Architecture Comparison for `id` & `Super`

| Dimension                   | `automerge-repo v2.x` (Legacy)              | `automerge-repo v3.0` + Subduction / Sedimentree       | `id` Native Requirement                            |
| :-------------------------- | :------------------------------------------ | :----------------------------------------------------- | :------------------------------------------------- |
| **Relay Privacy**           | Plaintext sync server (parses CRDT changes) | **Ciphertext-only** stratum hash reconciliation        | Zero-knowledge relay inside `Super` (`axum`)       |
| **Write Failure Semantics** | Silent retries; compaction hazard (`#774`)  | Loose commits, deferred compaction, fail-loud errors   | Explicit durability signals on mobile/offline      |
| **Document IDs & Loading**  | 16-byte IDs; sequential scheduler           | 32-byte IDs (16-byte compatible); parallel single-read | Instant workspace open across hundreds of docs     |
| **Revocation / Staging**    | Requires full history rewrite or fork       | `maskAuthor(doc, author, heads)` local whiteout        | Stage/reject AI-agent or revoked-member edits      |
| **Production Readiness**    | Mature (must be past `#774`)                | Alpha (`v3.0.0-alpha.1`); Keyhive unaudited            | Prototype behind feature flag; wait for GA + audit |

## 4. Performance, Trade-Offs & Failure Modes

- **Verified Performance Wins**: Mark-index lookup (`#1571`) cut end-of-100k-char `get_marks` reads from **9.05 ms to 1.6 µs** ([September '26](https://automerge.org/blog/2026-september/)), while `v3.0` single-read parallel loading and loose commits eliminate per-edit compaction stalls ([November '26](https://automerge.org/blog/2026-november/)).
- **Local View Filter != Cryptographic Erasure**: `maskAuthor` hides operations from local projections ("whiteout"), but underlying ops remain in the causal graph so peers can still verify history or re-reveal an author. True secret removal still requires epoch rotation (e.g., Keyhive/MLS) plus shallow snapshot truncation.
- **Pre-Production Alpha & Version Skew**: `automerge-repo v3.0.0-alpha.1` and `automerge-repo-keyhive` are pre-GA; `subduction_keyhive` (`#323`) lagged behind `keyhive_core` (`v0.7.0` vs. newer Keyline/causal-encryption releases), and Keyhive has no independent third-party security audit yet ([November '26](https://automerge.org/blog/2026-november/)).
- **Wasm & Android Implications**: `automerge` + `subduction_core` compile via `wasm-bindgen` for browser/`Launchpad` (backed by IndexedDB CAS storage) and to native Rust/JNI/UniFFI for Android and `Super` without Node.js, while `samod v0.15.0` and `automerge-py 0.2.0.dev` cover Rust/Python tooling interop.

## 5. Epistemic Classification

- **Verified Facts**: `Automerge.maskAuthor`/`isAuthorMasked`/`revealAuthor` (`#1581`, partial frontiers `#1595`), `get_marks` `9.05 ms -> 1.6 µs` (`#1571`), `automerge-repo v3.0` Subduction/Sedimentree architecture, 32-byte IDs, `defineDocType`, `sub(...)` sub-handles, `backend.peerId` Ed25519 auth, `#325`/`#326` fragment-boundary fixes, and `subduction_keyhive` tracking `keyhive_core v0.7.0` (`#323`) are verified directly from Automerge official docs and monthly reports ([Concepts](https://automerge.org/docs/reference/concepts/), [Repositories](https://automerge.org/docs/reference/repositories/), [November '26](https://automerge.org/blog/2026-november/)).
- **Vendor / Maintainer Claims**: Automerge docs characterize Sedimentree relays as requiring "very little CPU/memory overhead" and `v3.0` as faster on large imports and long text histories; exact latency/throughput numbers under `id`-scale multi-tenant load remain unmeasured locally.
- **Speculation / Forward Design**: Mounting `subduction_hyper` inside `Super`'s existing `axum` server with Iroh/QUIC peer transport should let `Super` serve as a zero-knowledge relay without a separate sync daemon once `automerge-repo v3.0` reaches GA.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **`id`**: Use `maskAuthor` as the staging primitive for AI-agent and guest edits (mask by default until accepted) and evaluate Sedimentree + `SubductionBackend` over Iroh/QUIC for ciphertext-only workspace sync.
- **`Super`**: Prototype mounting `subduction_hyper` as an `axum` route with upstream-only subscription propagation (`#298`) so `Super` acts as a dumb encrypted relay with zero plaintext document access.
- **`Launchpad` & `Roc`**: Keep pure-Roc application state decoupled from Automerge internals behind a `defineDocType` / Wasm boundary so browser tabs (`repo.id`) share one authenticated `SubductionBackend` without leaking JS/Wasm GC pressure into Roc cartridges.
- **`Fleet`**: Track `automerge-repo v3.0` GA and `subduction_keyhive` convergence in `Fleet` dependency checks; do not ship Keyhive encryption to production users until an external security audit completes.

## 7. Primary Citations

- [This Month in Automerge: November '26 (`maskAuthor`, `automerge-repo v3.0`, Subduction/Sedimentree)](https://automerge.org/blog/2026-november/)
- [This Month in Automerge: September '26 (`get_marks` `#1571`, `samod v0.15.0`)](https://automerge.org/blog/2026-september/)
- [Automerge Docs — Concepts (Sedimentree, `SubductionBackend`, Sub-handles, 32-byte IDs)](https://automerge.org/docs/reference/concepts/)
- [Automerge Docs — Repositories (`Repo`, `DocHandle`, `backend.peerId`, `defineDocType`)](https://automerge.org/docs/reference/repositories/)
