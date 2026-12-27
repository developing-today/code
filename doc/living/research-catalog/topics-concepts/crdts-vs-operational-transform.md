---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# CRDTs vs Operational Transform (OT)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#28668, #28659, #28444, #28275`
- **Related Entries:** [`prosemirror.md`](../software-tools/prosemirror.md), [`prosemirror-collab-steps.md`](../protocols-standards/prosemirror-collab-steps.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Conflict-Free Replicated Data Types (CRDTs) and Operational Transform (OT) are the two dominant paradigms for concurrent multi-user state convergence across collaborative documents, canvases, and shared worlds.

## 2. Architecture / Mechanics / Specification

- **CRDTs (Automerge, Loro, Yjs):** Algebraic commutativity/associativity/idempotence guarantees replicas converge in any message order without a central sequencer — ideal for offline-first P2P meshes.
- **OT (ProseMirror steps, Google Docs):** Operations are transformed against concurrent server-ordered steps using a single authoritative authority (simpler memory profile, compact history, explicit linear audit trail).
- **Authorization Difference:** Server-sequenced OT rejects unauthorized edits before committing; pure P2P CRDTs require signed op-logs + causal ACL enforcement.

## 3. State of the Art & Prior Art

- **Trade-offs:** CRDTs accumulate tombstones and metadata overhead on long-lived docs (mitigated by RLE/snapshot compaction); OT requires connectivity to a sequencer to resolve divergent offline edits cleanly.
- **Hybrid Pattern:** Use authoritative OT/journal logs for ranked/escrowed shared state and bounded CRDTs or last-write-wins registers for ephemeral presence/drafts.

## 4. Related Entities for Recursive Discovery

- `ecs-archetype-rollback` (queued Pass 2 discovery) — deterministic game-state rollback vs CRDT merge semantics.

## Supplemental: Relevance to `developing-today/code`

Directly informs `pkgs/id` journal-ordered collaborative ProseMirror steps (`#28275`, `#28290`, `#26263` conflict UX) vs offline P2P Iroh synchronization (`#28444`, `#13926`).

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
