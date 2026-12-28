# CRDTs vs. Operational Transform (OT)

- **Catalog Category**: Topics & Concepts
- **Status**: Active Baseline (`r2` — upgraded from `r1` Starter Draft)
- **Last Verified**: 2026-12-21
- **Tracking**: `Refs #20785`, `#28668`, `#28659`, `#28444`, `#28275`, `#28290`, `#26263`, `#13926`
- **Related Entries**:
  - [Loro vs. Yjs vs. Automerge (2026)](../decentralization-and-protocols/automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Event Graph Walker (Eg-walker) Hybrid CRDT/OT](../software-tools/loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md)
  - [ProseMirror](../software-tools/prosemirror.md)
  - [ProseMirror Collab Steps](../protocols-standards/prosemirror-collab-steps.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## Overview

Collaborative editing and local-first state synchronization rely on two classical convergence paradigms—**Operational Transformation (OT)** and **Conflict-free Replicated Data Types (CRDTs)**—plus a newer **hybrid event-graph replay** model (**Eg-walker**) that bridges their memory and topology trade-offs.

## Core Trade-Off Matrix

| Dimension                        | Server-Serialized OT (e.g., ProseMirror Collab)                | Pure CRDTs (Yjs, Automerge, Loro)                                             | Hybrid Event-Graph Replay (Eg-walker)                               |
| :------------------------------- | :------------------------------------------------------------- | :---------------------------------------------------------------------------- | :------------------------------------------------------------------ |
| **Authority / Topology**         | Requires central authority to impose linear step history       | Peer-to-peer / multi-master; arbitrary DAGs                                   | Peer-to-peer / arbitrary event DAGs                                 |
| **Offline & Long Branches**      | Rebase/transform cost grows with divergence; server bottleneck | Native offline editing & arbitrary branch merges                              | Native offline editing & arbitrary branch merges                    |
| **Runtime Memory Overhead**      | Minimal (plain document + small unconfirmed step queue)        | High (persistent per-character IDs & tombstones in RAM/disk)                  | Near-plain-text in RAM; temporary CRDT state discarded after merge  |
| **Rich-Text Schema Integrity**   | Strong—authority validates steps against document schema       | Requires careful mark/tree modeling (e.g., Peritext, Fugue, movable trees)    | Currently proven for plain text; rich-text/tree extensions emerging |
| **Garbage Collection & History** | Server compacts old steps freely                               | Yjs GCs by default (no native branch DAG); Automerge/Loro retain full history | Compact event graph on disk; critical versions bound partial replay |

## Architectural Decision Criteria

### When Operational Transform Wins

- A single authoritative server already owns persistence, authentication, and schema validation (e.g., [ProseMirror Collab Steps](../protocols-standards/prosemirror-collab-steps.md)).
- Clients are mostly online or tolerate short offline queues that rebase cleanly onto a linear server version.
- Strict structural invariants (nested tables, custom AST nodes, permissions per block) must be enforced atomically before broadcast.

### When CRDTs Win

- True **local-first** or **peer-to-peer** operation is required where devices edit offline for hours or days and sync over arbitrary meshes without a central coordinator (see [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)).
- Multi-device or multi-user branching, conflict-free merging, and deterministic convergence across untrusted relays (including E2EE relays) are first-class requirements.
- Library selection within the CRDT space hinges on bundle size, history needs, and tree semantics—detailed in [Loro vs. Yjs vs. Automerge (2026)](../decentralization-and-protocols/automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md).

### When Hybrid Event-Graph Replay (Eg-walker) Matters

- Traditional CRDTs force every replica to persist and load internal CRDT metadata even during strictly sequential editing. **Eg-walker** (Gentle & Kleppmann, 2024) stores an append-only event DAG alongside a plain document state (rope/piece table) and constructs a temporary CRDT _only_ across concurrent intervals between critical versions—combining P2P DAG support with OT-class memory efficiency (see [Event Graph Walker (Eg-walker)](../software-tools/loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md)).

## Integration Notes for `developing-today/code`

1. **ProseMirror-based web editors (`#28668`, `#28659`)**: Use ProseMirror's native authority-based OT when a single backend owns the document; switch to Yjs (`y-prosemirror`) when offline-first multi-tab or P2P sync is required.
2. **Encrypted / relay-blind sync (`#28275`, `#28290`)**: Server-side OT cannot transform opaque E2EE payloads; CRDTs or Eg-walker are mandatory when relays only forward ciphertext.
3. **Structured trees & hierarchical data (`#28444`)**: Avoid ad-hoc OT transforms on nested trees; evaluate Loro's native movable tree CRDT or Automerge's columnar DAG.

## Verified Sources

- [PkgPulse — Yjs vs Automerge vs Loro: CRDT Libraries Guide (2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
- [Gentle & Kleppmann — Collaborative Text Editing with Eg-walker: Better, Faster, Smaller (arXiv:2409.14252)](https://arxiv.org/html/2409.14252v1)
- [BAKO Blog — Ecosystem Analysis: Yjs vs. Automerge vs. Loro](https://blog.bako.co/ecosystem-analysis-yjs-automerge-loro)
