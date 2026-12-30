# Eg-walker Event-Graph Replay vs. Loro v1.5+ Moveable Tree for `id`

- **Slug**: `eg-walker-and-loro-15-moveable-tree-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Loro CRDT (v1.5+) & Eg-walker / Diamond Types (Late-2026 Refresh)](./loro-crdt-and-diamond-types-late-2026-refresh.md)
- **Related Research**:
  - [Benchmarking Automerge 3.5 vs. Loro 1.20 Rust/Wasm Footprint & History Compaction for id](./automerge-35-vs-loro-120-wasm-budget-for-id-web.md)
  - [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6 CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Automerge Mid-2026 (Hexane v1, redb, Iroh v1.0 Subduction & BeeKEM) vs. Loro 1.20](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
  - [Keyhive 0.6: Keyline Causal Encryption, Canonical Codec & BeeKEM Benchmarks](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
  - [Meadowcap Capabilities vs. Keyhive and UCAN for id](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
  - [Iroh 1.0 Modular Protocols: Gossip, Blobs & Docs (2026 Refresh)](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)

## 1. Executive Summary

This promotion resolves the three open `r1` verification questions for **`id`**: (1) how **Eg-walker** event-graph replay (`diamond-types`) compares to **Loro `v1.5+`**'s production **Moveable Tree** and **Fugue** containers on memory, load time, and Wasm budget; (2) how to sync a Loro `Moveable Tree` workspace hierarchy cleanly over **Iroh `1.0`** QUIC streams with **BLAKE3** chunked snapshots; and (3) what capability/encryption envelope (**Keyhive** vs. **Willow Meadowcap**) is required because neither Eg-walker nor Loro provides Byzantine fault tolerance or peer authorization.

The core architectural conclusion for `developing-today/code` is straightforward: **Eg-walker** (published by Joseph Gentle and Martin Kleppmann at **EuroSys '25**, `arXiv:2409.14252`) is the underlying breakthrough that eliminates persistent per-character CRDT tombstones in RAM by replaying a compact causal event graph into an ephemeral merge structure only across concurrent windows ([Eg-walker EuroSys '25](https://arxiv.org/abs/2409.14252)). However, `diamond-types` remains primarily a plain-text engine whose published Cargo crate lags git `main` ([diamond-types GitHub](https://github.com/josephg/diamond-types)). **Loro (`v1.5+`)** operationalizes Eg-walker's history/state split alongside **Fugue** non-interleaving text, **Rich Text**, **Shallow Snapshots**, and a cycle-free **Moveable Tree** (`Kleppmann et al.` + fractional indexing) in a transport-agnostic Rust + Wasm library ([Loro Tree Docs](https://loro.dev/docs/tutorial/tree), [Loro Movable Tree Blog](https://loro.dev/blog/movable-tree)). For `id`'s workspace file trees, outlines, and collaborative project graphs, Loro's native Moveable Tree is immediately usable over Iroh `1.0`, provided `id` wraps replication in an explicit capability and encryption layer and enforces shallow-snapshot compaction rules.

## 2. Architecture, Evolution & State Models

### 2.1 Eg-walker Event-Graph Replay (`diamond-types` & EuroSys '25)

Traditional collaborative editing forced a binary trade-off: Operational Transformation (OT) avoided persistent per-character metadata but required a central server or incurred $O(n^2)$ transformation cost when merging two offline branches of $n$ edits, while classic CRDTs (RGA, YATA) achieved decentralized convergence by retaining every historical character ID and tombstone in memory forever ([Eg-walker EuroSys '25 PDF](https://api.repository.cam.ac.uk/server/api/core/bitstreams/5b788146-546f-46f7-a40c-fe8bb94034f2/content)).

Eg-walker reframes collaborative editing as a pure function `replay(G)` over a causal **event graph** `G` (a DAG of operations with parent frontier pointers):

1. **Persistent Event Graph (`OpLog`)**: Stores compact positional operations (insert/delete at index) plus causal parent edges, rather than heavy CRDT origin pointers.
2. **Current Document State**: Maintained directly as plain text/data so local sequential edits run at near-native OT speed with zero persistent CRDT tombstones.
3. **Ephemeral Merge State**: When remote concurrent edits arrive, Eg-walker retreats to the lowest common ancestor (LCA) frontier, constructs a temporary CRDT state strictly over the concurrent window, resolves conflicts (satisfying Attiya et al.'s strong list specification and maximal non-interleaving), applies the resulting positional edits to the live document, and discards the temporary CRDT immediately ([Eg-walker EuroSys '25](https://arxiv.org/abs/2409.14252)).

### 2.2 Loro's Moveable Tree & Fractional Indexing

Loro combines an Eg-walker-inspired `OpLog` / `DocState` block architecture with a native **Moveable Tree** (`LoroTree`) based on Martin Kleppmann et al.'s _A Highly-Available Move Operation for Replicated Trees_ ([Loro Movable Tree Blog](https://loro.dev/blog/movable-tree)).

- **Cycle Prevention via Globally Ordered Undo/Redo**: Every move operation carries a globally ordered logical timestamp. When a remote move arrives out of timestamp order, Loro rolls back affected moves with higher timestamps, applies the incoming move if it does not introduce a cycle (ignoring unsafe cycle-forming moves), and replays subsequent moves deterministically so every peer converges on an acyclic tree ([Loro Movable Tree Blog](https://loro.dev/blog/movable-tree)).
- **Associated Node Metadata (`LoroMap`)**: Each `LoroTreeNode` owns a nested `LoroMap` container (`node.data`) that can hold arbitrary Loro sub-containers (Text, Rich Text, Maps, Lists), allowing an entire workspace tree and per-node properties to live in one causal graph ([Loro Tree Docs](https://loro.dev/docs/tutorial/tree)).
- **Sibling Ordering via Fractional Indexing**: Calling `enable_fractional_index(jitter)` assigns prefix-compressed fractional indices to sibling nodes (`moveBefore`, `moveAfter`). Loro explicitly notes that fractional indexing can exhibit interleaving under concurrent sibling insertions at the exact same gap, which is acceptable for layer trees, folders, and outlines where relative ordering matters more than character-level prose contiguity ([Loro Tree Docs](https://loro.dev/docs/tutorial/tree)).
- **Subtree Deletion Semantics**: Deleting a tree node emits a single causal deletion event for the target node rather than cascading individual child deletion events, keeping subscriber handlers concise ([Loro Tree Docs](https://loro.dev/docs/tutorial/tree)).

## 3. Comparative Matrix: Eg-walker (`diamond-types`) vs. Loro (`v1.5+`) vs. Automerge (`3.5`)

| Dimension                   | Eg-walker / `diamond-types`                                                             | Loro (`v1.5+` / `1.20`)                                                                  | Automerge (`3.5` + Repo `3.0`)                                                           |
| :-------------------------- | :-------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- |
| **Core Engine**             | Rust event-graph replay; ephemeral YATA-variant merge state                             | Rust + Wasm; Eg-walker-inspired block `OpLog`/`DocState` + Fugue + Moveable Tree         | Rust + Wasm; compressed columnar runtime (`3.0+`) + Hexane + Subduction                  |
| **Hierarchical Tree Moves** | Plain text on `main` (`more_types` branch experimental JSON; no native cycle-free tree) | Native `LoroTree` (Kleppmann cycle-free move + fractional indexing + per-node `LoroMap`) | No native cycle-free movable tree; requires app-level parent-pointer or list conventions |
| **History Compaction**      | Event-graph trimming requires causal horizon agreement                                  | Native **Shallow Snapshots** (`70–90%` typical size reduction; permanent redaction)      | Sedimentree commit/fragment compaction in Repo `3.0` (retains full history by default)   |
| **Web Wasm Footprint**      | Minimal for plain-text prototype builds                                                 | `~1.54 MB` min+gz (`1.20.0` full build, PkgPulse Apr 2026)                               | `~1.15 MB` min+gz (`3.5.0`, PkgPulse Apr 2026)                                           |
| **Built-in Auth / E2EE**    | None (assumes reliable non-Byzantine broadcast)                                         | None (transport- and auth-agnostic by design)                                            | Optional **Keyhive** E2EE + Padme padding in `automerge-repo 3.0`                        |

## 4. Benchmarks, Trade-Offs & Failure Modes

### 4.1 Observed Performance Characteristics

- **Eg-walker vs. Classic CRDTs**: On real collaborative text editing traces published with the EuroSys '25 artifact, Eg-walker improves load time, merge CPU time, and RAM footprint by orders of magnitude in sequential and low-concurrency cases while remaining only slightly slower than persistent CRDTs in worst-case high-concurrency merges ([Eg-walker EuroSys '25](https://arxiv.org/abs/2409.14252), [Zenodo Artifact](https://zenodo.org/records/13823409)).
- **Loro Block Format & Shallow Snapshots**: Loro's v1.0+ block-encoded `OpLog`/`DocState` with lazy block loading reported cutting parse time on a 1,659,541-operation document from **538 ms** (v0.16.12) to **17.9 ms** (new snapshot, 30x) and **14.4 ms** (shallow snapshot, 37x), while reducing encoded size from **23.43 MB** to **4.39 MB** (`depth=1` shallow snapshot) ([Loro 1.0 Blog](https://loro.dev/blog/v1.0)). Loro's Shallow Snapshot documentation reports typical **70–90%** snapshot size reductions when trimming old history ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

### 4.2 Failure Modes & Operational Risks

1. **Shallow-Snapshot Sync Horizon Mismatch**: In Loro, peers can only incrementally sync deltas against a shallow-trimmed document if their local frontier is at or after the shallow snapshot's truncation frontier ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)). An offline mobile peer returning with an older frontier must fall back to full shallow-snapshot replacement plus local-change re-application (or fetch cold-archived history).
2. **Concurrent Move Churn & Replay Amplification**: Under adversarial or buggy clients spamming rapid timestamp-skewed `move` operations on a deep tree, Kleppmann's undo/redo move algorithm must roll back and replay intervening moves. Rate-limiting remote ops per peer and bounding Lamport clock skew at the replication layer is mandatory.
3. **Fractional-Index Interleaving**: Concurrent sibling inserts at the same gap can interleave when using fractional indexing with low jitter. For `id`'s file trees (usually sorted lexicographically by name anyway) this is benign, whereas user-ordered outlines or storyboard tracks should set appropriate jitter (`enable_fractional_index(jitter)`) and avoid relying on fractional indices for prose text (use `LoroText` / Fugue instead).
4. **Non-Byzantine Assumption**: Both Eg-walker and Loro assume honest-but-concurrent peers. A malicious peer can forge timestamps, inject malformed tree depths, or flood tombstones unless updates are authenticated and schema-validated before import.

## 5. Syncing Loro Moveable Tree over Iroh `1.0` & Capability Envelopes

### 5.1 Iroh `1.0` + BLAKE3 Chunked Snapshot Pattern

Because Loro has zero transport coupling, it pairs cleanly with `id`'s **Iroh `1.0`** stack:

- **Control / Delta Stream (`iroh-gossip` or direct QUIC bidi stream)**: Exchange compact Loro frontier version vectors (`doc.version()`) on connect, then stream incremental `export({ mode: "update", from })` deltas framed with length prefixes.
- **Bulk Snapshot Bootstrap (`iroh-blobs` + BLAKE3/Bao)**: Whenever a peer's frontier predates the current shallow-snapshot floor (or delta payload exceeds a threshold such as `256 KiB`), publish the Loro `shallow-snapshot` as an immutable `iroh-blobs` content-addressed blob and send only the 32-byte BLAKE3 hash over the control stream. Joining peers verify chunks incrementally via Bao outboard proofs before importing into `LoroDoc`.
- **Cold History Archival**: Periodically export full `snapshot` archives to encrypted object storage (or pinned `iroh-blobs` archive nodes) before advancing the shallow-snapshot frontier, matching Loro's recommended archive-and-trim workflow ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

### 5.2 Byzantine & Permission Layer: Keyhive vs. Willow Meadowcap

Neither Loro nor `diamond-types` enforces read confidentiality or write permissions. For untrusted P2P peers in `id`:

- **Keyhive (BeeKEM + Keyline)**: Best fit when `id` needs dynamic group membership, forward/post-compromise key rotation, and content-opaque relay sync (each shared document adds a single group key leaf; Dec 2026 Keyhive adds Padme padding and secret zeroization) ([This Month in Automerge Dec '26](https://automerge.org/blog/2026-december/)). Loro binary updates and shallow snapshots can be encrypted as opaque Keyhive payloads and signed per-author before entering `LoroDoc::import`.
- **Willow Meadowcap**: Best fit when `id` needs fine-grained delegated capability attenuation over hierarchical path prefixes and time ranges (e.g., granting read-only or append-only access to a subtree without rotating a full group key tree).
- **Recommended Posture**: Reject unauthenticated raw Loro bytes at the Iroh ALPN boundary; require every incoming delta or snapshot hash to carry a valid signed capability envelope (Keyhive group epoch key for collaborative E2EE workspaces, or Meadowcap capability token for delegated read/write shares) and enforce max-bytes / max-ops-per-envelope limits before calling `LoroDoc::import`.

## 6. Cross-Platform, Wasm & Android Implications

- **Rust Native (`id` Desktop/CLI & `Fleet` Services)**: Linking `loro` natively in Rust avoids the `~1.54 MB` Wasm boundary entirely and gives direct zero-copy access to `LoroTree` and `iroh` streams on Tokio.
- **Browser / Wasm (`id` Web & `Launchpad`)**: Loro's full Wasm bundle (`~1.54 MB` min+gz in PkgPulse's Apr 2026 build) must be lazy-loaded via dynamic `import()` and cached in IndexedDB/CacheStorage rather than blocking first paint. Keep `LoroDoc` instances inside a dedicated Web Worker so snapshot parsing (`14–18 ms` on large histories) never stalls the main UI thread.
- **Android / Mobile**: Rust `loro` compiles cleanly for `aarch64-linux-android` via UniFFI or JNI (avoiding JS/Wasm overhead on mobile), but mobile clients have tighter RAM budgets and longer offline windows—making coordinated shallow-snapshot compaction and `iroh-blobs` bootstrap essential so mobile resumes stay fast.

## 7. Concrete Relevance to `developing-today/code`

- **`id` (Local-First Workspace & Knowledge Graph)**: Adopt **Loro `LoroTree` + `LoroMap`** as the leading candidate for hierarchical workspace trees, document outlines, and folder moves (where Automerge lacks a native cycle-free tree CRDT), synced over **Iroh `1.0`** QUIC streams with **BLAKE3 `iroh-blobs`** shallow-snapshot bootstrap and **Keyhive** capability/E2EE envelopes.
- **`Roc` (ROC Arcade Program)**: Collaborative level editors, entity-hierarchy inspectors, and multiplayer asset-tree tooling benefit directly from `LoroTree`'s cycle-free reparenting + fractional sibling order without risking orphaned subtrees during offline edits.
- **`Launchpad` (Web Portal & Onboarding)**: Avoid bundling Loro Wasm on marketing/landing routes; lazy-load the CRDT worker strictly inside authenticated collaborative workspace routes.
- **`Super` (Unified App Shell)**: Standardize a single Rust-core workspace sync trait (wrapping Loro or Automerge behind an explicit frontier/snapshot interface) so desktop, mobile, and web shells share identical sync and compaction semantics.
- **`Fleet` (Distributed Infrastructure & Sync Relays)**: Run content-opaque relay/pinning nodes (`iroh-blobs` + Keyhive/Subduction-style metadata headers) so `Fleet` nodes can store, compact-assist, and relay encrypted Loro snapshots without ever holding plaintext document keys.

## 8. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Eg-walker was published by Joseph Gentle and Martin Kleppmann at **EuroSys '25** (`arXiv:2409.14252`, DOI `10.1145/3689031.3696076`), separating a persistent event graph from an ephemeral merge CRDT discarded after replay ([Eg-walker EuroSys '25](https://arxiv.org/abs/2409.14252)).
  - Loro implements a native `LoroTree` based on Kleppmann et al.'s movable tree algorithm with cycle-preventing undo/redo, per-node `LoroMap` data containers, optional fractional indexing (`enable_fractional_index(jitter)`), and `shallow-snapshot` export mode ([Loro Tree Docs](https://loro.dev/docs/tutorial/tree), [Loro Movable Tree Blog](https://loro.dev/blog/movable-tree), [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
  - Loro shallow snapshots restrict incremental sync to peers at or after the shallow snapshot frontier ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
  - `diamond-types` warns on GitHub that its crates.io release lags git `main` and primarily targets plain text ([diamond-types GitHub](https://github.com/josephg/diamond-types)).
- **Vendor / Author Claims**:
  - Loro's v1.0 blog reports **30x–37x** faster parse times (`538 ms` -> `17.9 ms` / `14.4 ms`) and `23.43 MB` -> `4.39 MB` size reduction on a 1.66M-operation trace, and its docs claim **70–90%** typical shallow-snapshot savings ([Loro 1.0 Blog](https://loro.dev/blog/v1.0), [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
  - PkgPulse (Apr 2026) measures `Loro 1.20.0` at `~1.54 MB` min+gz Wasm vs. `Automerge 3.5.0` at `~1.15 MB` min+gz ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
- **Speculation / Open Engineering Work**:
  - Real-world latency and peak RAM of a 100k-edit `id` workspace combining `LoroTree` + nested `LoroText` over an Iroh `1.0` QUIC stream with Keyhive envelope encryption remain to be measured in a dedicated `id` benchmark harness.
  - Whether `id` should standardize on Loro (`LoroTree` + Fugue) or Automerge (`automerge-repo 3.0` + Subduction + Keyhive) across all document types depends on whether native cycle-free tree moves outweigh Automerge's turnkey Subduction/Keyhive sync ecosystem.

## 9. Primary Citations

1. [Collaborative Text Editing with Eg-walker: Better, Faster, Smaller — Gentle & Kleppmann, EuroSys '25 (`arXiv:2409.14252`)](https://arxiv.org/abs/2409.14252) & [Cambridge Repository PDF](https://api.repository.cam.ac.uk/server/api/core/bitstreams/5b788146-546f-46f7-a40c-fe8bb94034f2/content)
2. [Eg-walker Software Artifact & Editing Traces (Zenodo `13823409`)](https://zenodo.org/records/13823409)
3. [Loro CRDT — Tree Container Documentation](https://loro.dev/docs/tutorial/tree)
4. [Loro CRDT — Movable Tree CRDTs and Loro's Implementation (Liang Zhao, Jul 18, 2024)](https://loro.dev/blog/movable-tree)
5. [Loro CRDT — Shallow Snapshots Documentation](https://loro.dev/docs/concepts/shallow_snapshots)
6. [Loro CRDT — Loro 1.0 Architecture & Benchmarks](https://loro.dev/blog/v1.0)
7. [PkgPulse — Yjs vs. Automerge vs. Loro: CRDT Libraries 2026 (Apr 12, 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
8. [This Month in Automerge: December '26 (Repo 3.0, Subduction & Keyhive)](https://automerge.org/blog/2026-december/)
