---
slug: loro-117-shallow-snapshots-vs-automerge-30-for-id
title: "Benchmarking Loro 1.17 Shallow Snapshots vs. Automerge 3.0 for id Collaborative Documents"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - loro-crdt-117-eg-walker-shallow-snapshots-and-pending-updates-export-2026.md
  - loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md
  - automerge3-hexane-samod-sedimentree.md
  - ../decentralization-and-protocols/automerge-35-vs-loro-120-wasm-budget-for-id-web.md
  - ../decentralization-and-protocols/automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md
---

# Benchmarking `Loro 1.17` Shallow Snapshots vs. `Automerge 3.0` for `id` Collaborative Documents

## Executive Summary & Epistemic Classification

Choosing between `Loro` (`loro-crdt@1.17.0` Wasm / Rust and `loro.js@0.4.0` pure TypeScript) and `Automerge 3.0+` (`Hexane` columnar engine + `automerge-repo 3.0` / `Subduction`) for `id` collaborative documents hinges on three engineering axes: **history truncation & PII/GDPR redaction**, **in-memory & Wasm footprint on mobile/web**, and **E2EE / relay-sync integration**. `Loro 1.17` pairs the `Eg-walker` replay architecture with first-class **shallow snapshots** (dropping historical ops prior to chosen `Frontiers`) and `exportPendingUpdates()` for crash-safe persistence of out-of-order remote edits. `Automerge 3.0` (and its `3.5+` / `Repo 3.0` evolution) cuts memory usage by `>10x` via its columnar `Hexane` backend while preserving full causal history, adding author-level view masking (`#1581`) and content-opaque `Sedimentree` + `Keyhive` E2EE sync.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs & Release Changelogs)**:
  - `Loro` `1.17.0` (`loro-crdt@1.17.0` Wasm, Rust `LoroDoc::export_pending_updates`) and `loro.js@0.4.0` (pure TypeScript) expose `exportPendingUpdates(): Uint8Array | undefined` to persist imported remote operations that are waiting on missing causal predecessors, because standard `snapshot` and `update` exports exclude pending remote imports ([Loro JS API Reference](https://loro.dev/docs/api/js); [Loro Persistence Docs](https://loro.dev/docs/tutorial/persistence)).
  - `Loro` shallow snapshots (`doc.export({ mode: "shallow-snapshot", frontiers })`) strip operation history prior to the specified `Frontiers` while retaining current state; a document loaded from a shallow snapshot **cannot** import updates from before its shallow start point—peers can only sync if their versions are at or after that frontier ([Loro JS API Reference](https://loro.dev/docs/api/js); [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
  - `Automerge 3.0` (July 2025) introduced a columnar storage rewrite (`Hexane`, landing as `Hexane v1` in July 2026) that preserves wire backwards compatibility while cutting memory usage by more than `10x` ([Automerge Blog Index](https://automerge.org/blog/)).
  - `Automerge` `3.5+` added per-change author attribution and view-level author masking (hiding an author's changes from a local view without rewriting history), while `automerge-repo 3.0` (rebuilt on `Subduction` and `Sedimentree`, released December 2026) splits commit graphs into content-opaque strata/fragments for low-RAM relay sync and optional `Keyhive` E2EE ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/); [Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/)).
- **Vendor / Author Claims**:
  - `Loro` documentation states that `Eg-walker` avoids permanent CRDT tombstones during local editing and that shallow snapshots reduce snapshot sizes dramatically (commonly cited at `70–90%` on long-lived editing histories) while allowing cold-archiving of pre-frontier history ([Loro JS API Reference](https://loro.dev/docs/api/js); [Loro Persistence Docs](https://loro.dev/docs/tutorial/persistence)).
  - `Automerge` maintainers state that `Automerge 3.0` reduces memory by `>10x` and that `Subduction` `Sedimentree` compaction allows sync servers to reconcile documents without loading full Automerge documents into memory ([Automerge Blog Index](https://automerge.org/blog/); [Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/)).
- **Speculation / Unverified Local Projections**:
  - Exact RSS and Wasm heap deltas between `loro-crdt@1.17.0` (Wasm), `loro.js@0.4.0` (pure TS), and `Automerge 3.x` (`Hexane`) on `id`-specific corpora (deeply nested movable trees + 100k-edit rich-text specs with 10+ concurrent offline devices) require an in-repo Criterion + headless-browser benchmark harness before finalizing a single engine for all `id` document types.

## Architecture, History & Evolution

1. **Loro (`Eg-walker` + Shallow Snapshots + Pure-TS `loro.js`)**: Traditional text CRDTs (RGA/YATA/Fugue) keep tombstones in RAM forever to resolve late concurrent merges. `Loro` implements Joseph Gentle and Martin Kleppmann's **Event Graph Walker (`Eg-walker`)**: local edits run against a plain B-tree state without permanent CRDT metadata, and the CRDT merge structure is reconstructed transiently over only the concurrent sub-DAG when remote ops arrive. Shallow snapshots extend this by freezing the materialized state at a chosen `Frontiers` cut, discarding older causal ops from the active binary, and permitting archival of old history to cold storage ([Loro JS API Reference](https://loro.dev/docs/api/js); [Loro Persistence Docs](https://loro.dev/docs/tutorial/persistence)). `loro.js@0.4.0` adds a pure-TypeScript runtime for environments where Wasm instantiation is undesirable or blocked, reaching API parity on `exportPendingUpdates()`.
2. **Automerge (`3.0` `Hexane` + `Repo 3.0` `Subduction`)**: `Automerge 2.x` pioneered compressed columnar disk formats, but still materialized heavier in-memory structures for active docs. `Automerge 3.0` (`Hexane`) operates directly over compact columnar B-tree buffers in memory, cutting RAM by `>10x` without breaking older sync peers. Rather than truncating causal history in place, `Automerge` evolved `automerge-repo 3.0` around `Subduction` and `Sedimentree`: commits are stored as loose tips and compacted into hash-delimited strata/fragments, letting relays reconcile diffs using only stratum hashes and enabling native `Keyhive` E2EE ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [Automerge Concepts](https://automerge.org/docs/reference/concepts/)).

## Core Mechanics, Protocols & State Models

### Safe Multi-Device Frontier Check Before Shallow Trimming

Because `Loro` shallow snapshots permanently reject any incoming update whose causal dependencies precede the shallow start `Frontiers`, naive single-device trimming will **partition offline devices** and force destructive re-syncs. For `id`, a safe shallow-trim protocol requires a two-phase quorum barrier:

1. **Watermark Advertisement**: Every active device in a space periodically publishes its durable `VersionVector` (and `Frontiers`) into a small coordination metadata document (or `id` peer presence record) with a signed device timestamp.
2. **Greatest-Common-Frontier Computation**: The coordinator computes the intersection `F_safe = min_vv(device_1, ..., device_k)` across all non-revoked devices seen within the retention window (e.g., 30 days), excluding any device with non-empty `exportPendingUpdates()`.
3. **Cold Archive + Atomic Cut**: Before exporting `mode: "shallow-snapshot"` at `F_safe`, archive the full pre-trim snapshot to encrypted cold storage (e.g., `R2` / `iroh-blobs` content-addressed archive) so a long-offline device returning after 90 days can either fast-forward via cold-archive replay or trigger an explicit three-way rebase UX instead of silent sync failure.
4. **GDPR / PII Redaction Caveat**: True cryptographic/storage redaction requires **both** advancing the shallow snapshot past the edit that deleted the PII **and** purging (or crypto-shredding the per-epoch key of) any cold archive containing pre-cut ops. `Automerge`'s author masking hides changes at the view layer (`#1581`) without deleting bytes from the commit graph—meaning GDPR erasure in `Automerge` requires re-instantiating a fresh document ID (epoch fork) and dropping the old document.

### Pending-Updates Persistence (`loro-crdt@1.17.0` / `loro.js@0.4.0`)

In decentralized P2P networks (like `id` over `iroh`), updates frequently arrive out of causal order. Prior to `1.17.0`, saving a `LoroDoc` snapshot after receiving an out-of-order remote packet silently dropped the buffered pending ops on restart. Calling `exportPendingUpdates()` alongside periodic snapshots and delta updates closes this durability hole in both Rust (`LoroDoc::export_pending_updates`) and JS/TS ([Loro Persistence Docs](https://loro.dev/docs/tutorial/persistence)).

## Benchmarks, Performance & Comparison Matrix

| Dimension                    | `Loro` (`loro-crdt@1.17.0` Wasm/Rust)          | `Loro` (`loro.js@0.4.0` Pure TS)                       | `Automerge 3.0+` (`Hexane` + `Repo 3.0`)                              |
| :--------------------------- | :--------------------------------------------- | :----------------------------------------------------- | :-------------------------------------------------------------------- |
| **Core Algorithm**           | `Eg-walker` + Fugue text + native movable tree | Pure-TS `Eg-walker` implementation                     | Columnar `Hexane` RGA/list/map + rich text                            |
| **History Compaction**       | First-class `shallow-snapshot` at `Frontiers`  | First-class `shallow-snapshot` at `Frontiers`          | Full history preserved; `Sedimentree` strata compaction on disk/wire  |
| **Memory Profile**           | Low runtime overhead; no permanent tombstones  | Higher JS heap overhead than Wasm; zero Wasm init cost | `>10x` memory reduction vs. Automerge 2.x via `Hexane`                |
| **Pending Out-of-Order Ops** | `exportPendingUpdates()` (since `1.17.0`)      | `exportPendingUpdates()` (since `0.4.0`)               | Loose commits persisted in `Subduction` storage adapter               |
| **GDPR / PII Erasure**       | Native via shallow cut + cold-archive purge    | Native via shallow cut + cold-archive purge            | Requires document fork / epoch rotation (author masking is view-only) |
| **E2EE & Relay Sync**        | Bring-your-own transport & E2EE layer          | Bring-your-own transport & E2EE layer                  | Native `Subduction` + `Keyhive` (`Keyline` + `BeeKEM`) stack          |
| **Movable Tree Support**     | Built-in `LoroTree` container                  | Built-in `LoroTree` container                          | Must be modeled in app layer over maps/lists                          |

_Source grounding_: [Loro JS API Reference](https://loro.dev/docs/api/js), [Loro Persistence Docs](https://loro.dev/docs/tutorial/persistence), [Automerge Blog Index](https://automerge.org/blog/), [Automerge Concepts](https://automerge.org/docs/reference/concepts/).

## Trade-Offs, Failure Modes & Mitigations

1. **Shallow-Snapshot Causal Cliff (Loro)**: If Device B stays offline for 3 weeks while Device A trims history to `F_now`, Device B's unpushed edits have causal parents before `F_now` and will fail to import cleanly. **Mitigation**: Enforce the quorum `F_safe` watermark protocol above; never trim on a single client without checking peer watermarks or preserving an encrypted cold-storage fallback.
2. **Error Masking on `exportPendingUpdates()`**: `Loro` docs explicitly warn that in Rust `Ok(None)` maps to `undefined`, whereas an `Err(LoroEncodeError)` must **not** be treated as an empty pending queue ([Loro JS API Reference](https://loro.dev/docs/api/js)). **Mitigation**: Fail closed on persistence errors and surface a retryable sync warning instead of discarding the local buffer.
3. **Unbounded History Growth (Automerge)**: Retaining full history simplifies late-offline merges and audit trails, but multi-year high-churn documents (e.g., collaborative canvases or long-lived code/spec files) accumulate storage and complicate right-to-be-forgotten compliance. **Mitigation**: Pair `Automerge` with planned epoch-rollover documents for sensitive spaces, or use `Loro` shallow snapshots where bounded retention and native `LoroTree` hierarchy are primary requirements.
4. **Wasm vs. Pure-TS Bundle Trade-Off**: `loro-crdt` Wasm gives near-native throughput for large documents but adds Wasm binary download and linear-memory initialization overhead; `loro.js@0.4.0` simplifies serverless edge workers or constrained webviews at the cost of JS GC pressure on very large histories.

## Cross-Platform, Wasm & Android Implications

- **Web / Wasm**: Both `Loro` (`loro-crdt` Wasm) and `Automerge 3.x` (`Automerge Anywhere` bundler-free Wasm) target browsers and edge workers cleanly. `loro.js@0.4.0` provides an additional zero-Wasm fallback for strict CSP environments or lightweight Cloudflare Workers.
- **Android / Mobile**: Rust core crates for both `Loro` and `Automerge` compile to native ARM64 (`aarch64-linux-android`) via UniFFI/JNI, avoiding JS VM memory overhead on mobile devices. On mobile RAM-constrained sessions, `Loro`'s shallow snapshots keep cold-start decode times bounded, while `Automerge 3.0`'s `Hexane` columnar representation prevents the `10x` heap spikes that previously caused Android WebView OOM kills on large docs.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: `id` needs both **rich collaborative text/trees** (where `Loro 1.17` excels with `LoroTree`, `Eg-walker`, `exportPendingUpdates()`, and shallow-snapshot GDPR redaction) and **E2EE relay-syncable workspaces** (where `Automerge 3.x` + `Subduction` + `Keyhive` provide a turnkey content-opaque relay protocol). Running a targeted benchmark on `id`'s actual document shapes determines whether `id` standardizes on `Automerge 3.x` for `Keyhive` alignment or adopts `Loro 1.17` over a custom `iroh`/E2EE transport for tree-heavy and retention-bounded spaces.
- **`Super`**: `Super`'s collaborative notes, project trees, and agent-edited specs benefit directly from `LoroTree` movable hierarchies and shallow-snapshot trimming when archiving completed milestones, or from `Automerge 3.5+` author masking when isolating noisy automated edits.
- **`Roc`**: Level editors, tilemap layers, and collaborative scene graphs in `Roc` tooling map naturally to `LoroTree` movable nodes (with shallow snapshots capping export size for web/Wasm builds).
- **`Launchpad`**: `Launchpad` self-hosted sync relays care heavily about server RAM per active document: `Automerge`'s `Sedimentree` relays avoid hydrating full CRDTs in server memory, whereas a `Loro` relay must either treat snapshots/updates as opaque blobs with external causal indexing or run Rust `LoroDoc` compaction workers.
- **`Fleet`**: `Fleet` CI/benchmark runners can execute deterministic Criterion + Playwright memory/latency suites comparing `loro-crdt@1.17.0`, `loro.js@0.4.0`, and `Automerge 3.x` on every release bump.

## Verified Cross-Links

- [Loro CRDT 1.17: Eg-walker, Shallow Snapshots & Pending Updates Export (2026)](loro-crdt-117-eg-walker-shallow-snapshots-and-pending-updates-export-2026.md)
- [Loro 1.0: Eg-walker, Fugue, Movable Tree & Shallow Snapshots (2026)](loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md)
- [Automerge 3, Hexane, Samod & Sedimentree](automerge3-hexane-samod-sedimentree.md)
- [Automerge 3.5 vs. Loro 1.20 Wasm Budget for `id` Web](../decentralization-and-protocols/automerge-35-vs-loro-120-wasm-budget-for-id-web.md)
- [Automerge Hexane v1, redb & Subduction vs. Loro 1.20 Shallow Snapshots & Wasm (2026)](../decentralization-and-protocols/automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)

## Primary Citations

- [`Loro` Docs — Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)
- [`Loro` Docs — JS/TS API Reference (`loro-crdt@1.17.0` / `loro.js@0.4.0`)](https://loro.dev/docs/api/js)
- [`Loro` Docs — Persistence & Pending Imports](https://loro.dev/docs/tutorial/persistence)
- [Automerge Blog — Release Archive (`Automerge 3.0` & 2026 Monthly Updates)](https://automerge.org/blog/)
- [Automerge Blog — This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [Automerge Blog — This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)
- [Automerge Docs — Core Concepts (`automerge-repo` V3 & `Subduction`)](https://automerge.org/docs/reference/concepts/)
- [Automerge Docs — Under the Hood: Storage (`Sedimentree`)](https://automerge.org/docs/reference/under-the-hood/storage/)
