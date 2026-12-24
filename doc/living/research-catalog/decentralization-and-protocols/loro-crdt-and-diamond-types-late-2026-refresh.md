# Loro CRDT (v1.5+) & Eg-walker / Diamond Types (Late-2026 Refresh): Event-Graph Replay, Fugue, Moveable Trees & Memory Trade-Offs

- **Slug**: `loro-crdt-and-diamond-types-late-2026-refresh`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Automerge 3.5 vs. Loro 1.2.0 vs. Yjs 13.6 CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Automerge 3.5 vs. Loro 1.2.0 Wasm Budget for id Web](./automerge-35-vs-loro-120-wasm-budget-for-id-web.md)
  - [yrs 0.25 to 0.28 (2025-2026): Rust Yjs CRDT, ywasm & Deep-Nesting DoS](./yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md)
  - [y-octo 0.4.0 (AFFiNE Rust Yjs CRDT) vs. yrs 0.28](./y-octo-040-affine-rust-yjs-crdt-2025-2026-vs-yrs-028-y-crdt-795-wasm-interop-and-lean-formalization-2026.md)
  - [Starter: Eg-walker Event-Graph Replay vs. Loro v1.5+ Moveable Tree for id](./eg-walker-and-loro-15-moveable-tree-for-id-starter.md)

## Executive Summary

The **Eg-walker (Event Graph Walker)** algorithm — published by Joseph Gentle and Martin Kleppmann at **EuroSys '25** (March 30–April 3, 2025) and pioneered in Rust via **`diamond-types`** — reshaped modern CRDT design by separating **persistent causal history** (a compact event graph) from **ephemeral merge state** (a temporary CRDT structure built only to reconcile concurrent edits and then discarded) ([Eg-walker arXiv / EuroSys '25](https://arxiv.org/abs/2409.14252), [Eg-walker HTML](https://arxiv.org/html/2409.14252v1), [diamond-types GitHub](https://github.com/josephg/diamond-types)).

Building directly on that lineage, **Loro CRDT (`v1.5.0`, Oct 2026)** packages high-performance Rust + Wasm local-first primitives — **Fugue** non-interleaving text/lists, **Rich Text CRDT**, **Moveable Tree** (highly-available hierarchical moves), and Git-like full version history — while staying completely agnostic to UI, auth, storage, and transport ([Loro CRDT](https://loro.dev/), [Loro v1.5.0 Changelog](https://loro.dev/changelog/v1.5.0), [Loro Releases](https://github.com/loro-dev/loro/releases)).

## Architectural Comparison (Verified)

| Dimension                       | Eg-walker / `diamond-types` (Rust)                                                                     | Loro CRDT (`v1.5.0+`, Rust/Wasm)                                                        | Classic State-Heavy CRDTs (e.g., older Yjs/RGA)          |
| ------------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| **Core Algorithm**              | Hybrid CRDT/OT event-graph replay; temporary CRDT built on demand and discarded                        | Eg-walker-inspired history + **Fugue** (text/list) + **Moveable Tree** + Rich Text CRDT | Persistent per-character CRDT tombstones/metadata in RAM |
| **Offline / Branch Merge Cost** | Avoids OT's $O(n^2)$ divergence penalty while keeping RAM orders of magnitude lower than classic CRDTs | Fast local/remote merge with full Git-like version travel                               | Fast merge, high permanent RAM & load-time overhead      |
| **Data Model**                  | `diamond-types` main focuses on plain text (`more_types` branch adds JSON types)                       | Full JSON-like types: Text, Rich Text, List, Movable List, Map, **Moveable Tree**       | Text, Map, Array (tree moves rarely native)              |
| **Ecosystem / Packaging**       | Rust (`diamond-types`, note crates.io lags git main), Wasm/npm                                         | Rust crate + Wasm/JS/Swift/Python bindings; bring-your-own storage & transport          | Broad editor bindings (ProseMirror, CodeMirror, TipTap)  |

## Key Technical Insights & Trade-Offs (Verified)

1. **Why Eg-walker Beats Both Pure OT and Classic CRDTs**:
   - In pure OT, merging two offline branches of $n$ operations requires at least $O(n^2)$ transformations ([Eg-walker EuroSys '25](https://arxiv.org/pdf/2409.14252)).
   - Classic CRDTs avoid $O(n^2)$ merges by keeping every historical character ID and tombstone in RAM forever.
   - **Eg-walker** stores only the compact causal event graph on disk plus the current plain-text state, reconstructing a tiny temporary CRDT _only_ over the concurrent window during merge and discarding it immediately — satisfying Attiya et al.'s strong list specification and strong eventual consistency under non-Byzantine reliable broadcast ([Eg-walker HTML](https://arxiv.org/html/2409.14252v1)).
2. **Loro's Moveable Tree & Rich Text Advantage**: For applications that model folders, scene graphs, or nested documents, Loro's native **Moveable Tree** (implementing Kleppmann et al.'s _A Highly-Available Move Operation for Replicated Trees_) avoids the cycle-creation bugs that plague ad-hoc parent-pointer maps in generic JSON CRDTs ([Loro CRDT](https://loro.dev/)).
3. **Production Caveats**:
   - `diamond-types` itself explicitly warns that its published Cargo crate is out of date compared to git `main` and primarily targets plain text ([diamond-types GitHub](https://github.com/josephg/diamond-types)).
   - Neither Eg-walker nor Loro assumes Byzantine resistance; pairing them with **Keyhive** / **Willow Meadowcap** / **Iroh** authenticated sync is required for untrusted P2P peers.

## Relevance to `developing-today/code` (`id`, ROC Arcade, Local-First Workspace)

- **Workspace File Trees & Scene Graphs**: Loro's native **Moveable Tree** + Git-like version history directly addresses **id**'s need for conflict-free hierarchical workspaces (and potential collaborative level/entity trees in ROC Arcade tools) without inventing a custom cycle-free tree CRDT.
- **Transport Independence**: Because Loro brings zero transport/storage lock-in, it composes cleanly on top of **Iroh `1.0`** streams, **Subduction**, or **Cloudflare Durable Objects** relays.

## Primary Citations

1. [Collaborative Text Editing with Eg-walker: Better, Faster, Smaller (Gentle & Kleppmann, EuroSys '25 / arXiv:2409.14252)](https://arxiv.org/abs/2409.14252) & [HTML Version](https://arxiv.org/html/2409.14252v1) — Event-graph replay, temporary CRDT discard, $O(n^2)$ OT contrast, strong list specification.
2. [josephg/diamond-types (GitHub)](https://github.com/josephg/diamond-types) — Rust implementation, positional OT interop, Cargo staleness note, `more_types` branch.
3. [Loro CRDT Official Site](https://loro.dev/) & [Release Loro v1.5.0 (Oct 22, 2026)](https://loro.dev/changelog/v1.5.0) — Fugue text/list, Rich Text CRDT, Moveable Tree, Git-like version control, transport-agnostic design.
4. [Loro GitHub Releases](https://github.com/loro-dev/loro/releases) — Release tracking for Rust & Wasm builds.
