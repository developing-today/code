# Automerge `maskAuthor`, `automerge-repo v3.0` on Subduction/Sedimentree, and Go/Python Interop (Late 2026)

- **Slug**: `automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [Automerge `maskAuthor` & `automerge-repo v3.0` Subduction for `id` and `Super` (Starter)](./automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter.md)
  - [Sigsum v2, C2SP `tlog-witness` v1.1 (`ML-DSA-44`), and `tlog-tiles` vs. Reed (Late 2026)](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
  - [Automerge Hexane v1, redb, Subduction vs. Loro 1.20](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
  - [STATUS-lane2-b063](../STATUS-lane2-b063.md)

## Executive Summary

Between August and November 2026, the Automerge ecosystem underwent a major architectural shift across core CRDT provenance, sync transport, and multi-language interoperability. Following `Automerge v3.5.0` (JS) / `automerge v0.12.0` (Rust) and `samod v0.15.0` in September 2026 ([This Month in Automerge: September '26](https://automerge.org/blog/2026-september/)), October–November 2026 delivered:

1. **Non-destructive author masking (`#1581`, `#1595`)** via `Automerge.maskAuthor(doc, author, heads)` / `revealAuthor`, letting replicas hide post-revocation or rogue-agent edits without breaking causal history.
2. **`automerge-repo v3.0.0-alpha.1`**, rebuilt on a **Subduction + Sedimentree** backend with loose commit storage, parallel single-read loading, 32-byte document IDs, and fail-loud writes ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).
3. **Ecosystem interop expansion**: `subduction_hyper` (Axum extractor), upstream-only subscription propagation (`#298`), Probo's pure-Go Automerge V2 implementation with differential fuzzing against Rust/JS, `automerge-py 0.2.0.dev` async `automerge.repo`, and `pushwork@3.0.0-sk.0` E2EE directory sync over Subduction + Keyhive ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)).

## Architecture & Key Changes

### 1. Author Provenance & Non-Destructive Masking (`maskAuthor`)

- **Two-stage rollout**: Automerge `v3.5.0` / `0.12.0` (Sep 2026) introduced per-change author attribution while sealing Hexane internal types out of the public Rust API (`0.11.0`, Aug 2026) ([This Month in Automerge: August '26](https://automerge.org/blog/2026-august/), [September '26](https://automerge.org/blog/2026-september/)). In Oct/Nov 2026, Fintan Halpenny landed **`Automerge.maskAuthor(doc, author, heads)`**, `isAuthorMasked`, and `revealAuthor` (`#1581`) ([November '26](https://automerge.org/blog/2026-november/)).
- **Write frontier semantics**: `heads` defines a _write frontier_—changes by `author` up to the frontier remain visible while subsequent changes are hidden locally without deleting ops or mutating document heads. Alex Good extended masking to work with _partial_ write frontiers (`#1595`) so replicas need not wait for every head before rendering.
- **Performance**: Masked reads query Automerge's internal indexes instead of full-document scans, and document load skips reindexing when a mask hides nothing. Separately, `get_marks` (`#1571`) switched to the mark index, cutting end-of-100k-char mark reads from **`9.05ms` to `1.6µs`** ([September '26](https://automerge.org/blog/2026-september/)).

### 2. `automerge-repo v3.0.0-alpha.1` & Subduction / Sedimentree

- **Architectural simplification**: Replaces direct network/storage adapter wiring and the old scheduler with a **Sedimentree** backend (first implementation on **Subduction**). Each document owns its state; `Repo` maps IDs to documents ([November '26](https://automerge.org/blog/2026-november/)).
- **Storage & API upgrades**:
  - **Loose commits + deferred compaction**: Edits persist as loose commits and compact asynchronously later; write failures stop and surface explicitly rather than retrying silently.
  - **Single-read parallel loading & 32-byte IDs**: Each document loads in one storage read (parallel across docs); 32-byte doc IDs are supported alongside backward-compatible 16-byte URLs.
  - **New APIs**: `Repo.query()` returns a subscribable observable; `DocHandle.hasHeads` checks convergence to target heads; `DocHandle.changeAt` returns a `Promise` of new heads.
- **Subduction & Sedimentree (`subduction_core v0.20.0`, `@automerge/subduction v0.26.0`, `@automerge/automerge-subduction v0.21.0`)**:
  - **Hash-zero strata**: Sedimentree cuts the commit graph where commit hashes end in trailing zeros (`…0`, `…00`, `…000`), creating deterministic encrypted strata so ciphertext-only relays can diff documents by comparing a handful of stratum hashes without plaintext access ([November '26](https://automerge.org/blog/2026-november/)).
  - **Relay & transport hardening**: Subscriptions propagate upstream-only (`#298`) so hubs stop fanning subscriptions out to every client; relays wait for upstream fetches before answering (`#334`); Sedimentree fragment-boundary sync bugs fixed (`#325`, `#326`); oversized wire metadata returns an error instead of panicking (`#348`); `subduction_hyper` mounts Subduction WebSockets directly inside Rust `hyper`/`axum` servers alongside WebSocket, HTTP long-poll, and **Iroh/QUIC** transports ([September '26](https://automerge.org/blog/2026-september/), [November '26](https://automerge.org/blog/2026-november/)).

### 3. Multi-Language Interop (`samod`, Go, Python)

- **Rust (`samod v0.15.0`)**: Wire-compatible with JS `automerge-repo` and adds binding transports to authenticated peer IDs ([September '26](https://automerge.org/blog/2026-september/)).
- **Go (Probo)**: Pure-Go Automerge V2 implementation reporting full V2 wire/state parity with Rust & JS via differential fuzzing, plus an `automerge-repo` client and ProseMirror bridge.
- **Python (`automerge-py 0.2.0.dev`)**: Async `automerge.repo` interoperating with JS `automerge-repo`, adding authors/commit metadata, ephemeral messages, read-only sync, and per-peer share policies on `main` ([November '26](https://automerge.org/blog/2026-november/)).

## Trade-Offs, Failure Modes & Limitations

1. **Alpha status & un-audited crypto**: `automerge-repo v3.0.0-alpha.1` and `automerge-repo-keyhive v0.8.0-alpha.1` remain pre-production; Keyhive has no independent security audit yet and deliberately trades forward secrecy for full-history causal decryption + post-compromise security ([November '26](https://automerge.org/blog/2026-november/)).
2. **Masking is local view filtering, not cryptographic erasure**: `maskAuthor` hides ops from your local projection ("whiteout"); peers still store underlying ops for causal integrity and potential re-granting.
3. **2.x compaction safety**: In `automerge-repo` 2.x, `#774` fixed a critical bug where importing an older copy under the same doc ID could delete newer stored changes during compaction—teams staying on 2.x must upgrade past `#774`.
4. **Evidence vs. speculation**: Release versions, PR numbers, `9.05ms -> 1.6µs` benchmark, and Sedimentree/Subduction fixes are verified from official Automerge monthly blog posts (Aug–Nov 2026). Stable `automerge-repo v3.0` GA date and `subduction_keyhive` upgrade from `keyhive_core v0.7.0` to `v0.10.0` are pending upstream work.

## Cross-Platform, Wasm & Android Implications

- **Wasm**: `subduction_core` exposes `get_head(id)` in Wasm storage with preserved underlying error causes (`#317`); Rust `automerge` + `keyhive_core` compile via `wasm-bindgen` so browser and native share one core.
- **Android / Native Rust**: `samod 0.15` + `subduction_hyper` + Iroh/QUIC transport enable native Rust sync daemons and Android JNI/UniFFI clients without running Node.js.

## Concrete Relevance to Our Projects

- **`id` (Local-First Identity & Collaboration)**: `maskAuthor` is immediately useful both for Keyhive revocation and for sandboxing/reviewing AI agent edits before accepting them into a user document. Subduction's Iroh/QUIC transport aligns directly with our Iroh mesh stack.
- **`Super` & `Fleet`**: Mounting `subduction_hyper` inside existing Rust `axum` services lets `Super` act as a dumb ciphertext-only Sedimentree relay without deploying a separate sync daemon.
- **Multi-language tooling**: `automerge-py` async repo and `samod 0.15` let Python scripts and Rust daemons sync live Automerge docs directly with browser clients.

## Citations

- [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [This Month in Automerge: September '26](https://automerge.org/blog/2026-september/)
- [This Month in Automerge: August '26](https://automerge.org/blog/2026-august/)
