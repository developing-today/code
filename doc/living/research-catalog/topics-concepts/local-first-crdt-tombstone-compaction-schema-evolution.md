# Local-First CRDT Garbage Collection, Tombstone Compaction & Schema Evolution

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`, `#28275`
- **Related Entries:** [`cambria-lenses-local-first-schema-migration.md`](cambria-lenses-local-first-schema-migration.md), [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md), [`prosemirror-collab-steps.md`](../protocols-standards/prosemirror-collab-steps.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

In production local-first applications, two long-horizon problems dominate total cost of ownership after initial sync works: **(1) unbounded CRDT metadata/tombstone growth** (deleted characters and causal history bloating memory, disk, and sync payloads), and **(2) decentralized schema evolution** (old and new app versions concurrently editing the same replicated document without a central migration server). Solving both requires explicit compaction boundaries and additive/lens-based schema discipline.

## 2. Tombstone Compaction & Garbage Collection Trade-Offs

### 2.1 Why CRDTs Keep Tombstones

Sequence CRDTs (RGA, YATA/Yjs, Fugue, Automerge) anchor every insertion relative to a neighbor operation ID. If a deleted item's ID were immediately erased while an offline peer still holds an unmerged insertion referencing that ID, merging later would either lose causal order or diverge.

### 2.2 Library Approaches: Yjs vs. Automerge vs. Loro

- **Yjs (`gc: true` default)**: Aggressively garbage-collects deleted item _contents_ into compact `GC` structs (retaining only ID ranges/lengths needed for structural resolution) and supports snapshot-based pruning ([Yjs README](https://github.com/yjs/yjs/blob/main/README.md), [Yjs vs. Automerge vs. Liveblocks](https://kanopylabs.com/blog/yjs-vs-automerge-vs-liveblocks)). Turning `gc` off bloats long-lived documents; Yjs maintainers instead recommend keeping `gc: true` and storing periodic encoded snapshots in separate DB entries for version history ([Yjs Forum — Yjs vs. Loro](https://discuss.yjs.dev/t/yjs-vs-loro-new-crdt-lib/2567)).
- **Automerge & Loro**: Retain full causal edit history by default (compressed column-wise in Automerge 2/3 and Eg-walker/Loro) to support native **time travel**, diffing, and branching/merging ([Yjs Forum — Yjs vs. Loro](https://discuss.yjs.dev/t/yjs-vs-loro-new-crdt-lib/2567), [Yjs vs. Automerge vs. Liveblocks](https://kanopylabs.com/blog/yjs-vs-automerge-vs-liveblocks)). For multi-year documents where full history becomes prohibitive, applications periodically perform a **document epoch cutover** (minting a fresh compacted CRDT document from the current materialized state and archiving the old history blob).

## 3. Decentralized Schema Evolution & Cambria Lenses

Unlike centralized SQL databases where `ALTER TABLE` runs atomically once, local-first apps must simultaneously preserve **backward compatibility** (new code reading old documents) and **forward compatibility** (old code tolerating documents written by newer releases) ([Offline Protocol — Local-First Schema Migrations](https://www.offlineprotocol.com/learning/local-first/how-do-schema-migrations-work-in-local-first-apps), [Ink & Switch — Project Cambria](https://www.inkandswitch.com/cambria/)).

### 3.1 Five Production-Safe Rules

1. **Add, never rename or repurpose**: Adding an optional field with a sensible default is safe in both directions; copy-and-delete renames (e.g., `authors` → `contributors`) cause silent data loss when an offline old client keeps writing to the old field ([Offline Protocol](https://www.offlineprotocol.com/learning/local-first/how-do-schema-migrations-work-in-local-first-apps)).
2. **Preserve unknown fields**: Older clients must round-trip unrecognized map keys untouched instead of stripping them on save.
3. **Centralize defensive reads**: Normalize missing/legacy fields in a single codec/adapter boundary rather than scattering "shotgun parsing" checks across UI code ([Ink & Switch — Project Cambria](https://www.inkandswitch.com/cambria/)).
4. **Embed explicit schema version tags**: Record the writer's schema version inside the document metadata so peers know which translation rules apply and when a peer is below the minimum supported sync floor.
5. **Bidirectional Lenses (Cambria)**: Ink & Switch's **Project Cambria** connects a graph of schemas via declarative **bidirectional lenses** (YAML/JSON) that translate both whole JSON documents and incremental JSON Patches between versions, automatically generating TypeScript types and JSON Schemas ([Ink & Switch — Project Cambria](https://www.inkandswitch.com/cambria/), [`inkandswitch/cambria-project`](https://github.com/inkandswitch/cambria-project)).

## 4. Failure Modes & Operational Gotchas

1. **Non-invertible cardinality changes**: Translating a 1-to-many field back to a 1-to-1 field (e.g., multiple issue assignees viewed by an old single-assignee client) is inherently ambiguous when the old client deletes the sole visible assignee — Cambria explicitly flags non-bijective edits as a fundamental limit of bidirectional lenses ([Offline Protocol](https://www.offlineprotocol.com/learning/local-first/how-do-schema-migrations-work-in-local-first-apps), [Project Cambria](https://www.inkandswitch.com/cambria/)).
2. **Compacting while an offline peer is still active**: Hard-pruning causal history without either (a) a causal stability watermark across all known replicas or (b) an explicit new document ID/epoch causes divergent state or sync rejection when a months-offline device reconnects.
3. **Testing only N-1 → N upgrades**: In local-first apps, devices skip multiple releases; CI must test mixed-version concurrent edits across _every_ still-supported schema version ([Offline Protocol](https://www.offlineprotocol.com/learning/local-first/how-do-schema-migrations-work-in-local-first-apps)).

## 5. Cross-Platform, Wasm & Android Implications

- **Mobile/Wasm memory budgets**: On mobile Safari and mid-range Android WebViews, unbounded CRDT history causes OOM crashes long before desktop browsers notice; keeping `gc: true` (Yjs) or shallow/compacted snapshots (Automerge/Loro) with lazy history archival is essential.
- **Mixed release skew**: Android Play Store staged rollouts and offline PWA caches guarantee multi-week version skew across a user's own devices — making additive-only schemas + unknown-field preservation non-negotiable.

## 6. Evidence Quality & Source Separation

- **Verified facts**: Yjs `gc` behavior and snapshot-based versioning recommendation, Automerge/Loro default full-history retention, Cambria's bidirectional lens graph (document + patch + JSON Schema/TS generation), Cambria's explicit research/non-production status, and the rename/cardinality failure modes are verified from Yjs docs/forums, Ink & Switch's Cambria essay/repo, and Offline Protocol guides.
- **Engineering recommendations**: Document epoch cutovers and CI mixed-version sync matrices are production local-first engineering practices for `developing-today/code`.

## 7. Related Entities for Recursive Discovery

- [`cambria-lenses-local-first-schema-migration.md`](cambria-lenses-local-first-schema-migration.md) — Starter draft diving into Cambria's lens combinators and Automerge integration.
- **Causal Stability / Dotted Version Vectors** — Formal distributed-systems criterion for knowing when all peers have observed a causal frontier.
- **Shallow Snapshots (Automerge 2/3)** — Truncating historical changes before a chosen heads frontier while preserving forward sync for up-to-date peers.

## Supplemental: Relevance to `developing-today/code`

- **`id` & `Super` document longevity (`#28275`)**: Enforce additive-only CRDT schemas with unknown-field preservation and an explicit `schema_version` key in all `id`/`Super` synced documents, plus a CI mixed-version sync test matrix so mobile/PWA version skew never corrupts user state.

## 8. Primary Citations & Links

- [Project Cambria: Translate Your Data with Lenses — Ink & Switch](https://www.inkandswitch.com/cambria/)
- [`inkandswitch/cambria-project` — GitHub](https://github.com/inkandswitch/cambria-project)
- [How Do Schema Migrations Work in a Local-First App? — Offline Protocol](https://www.offlineprotocol.com/learning/local-first/how-do-schema-migrations-work-in-local-first-apps)
- [Yjs README (GC & CRDT Algorithm) — GitHub](https://github.com/yjs/yjs/blob/main/README.md)
- [Yjs vs. Loro Discussion (GC & Versioning) — Yjs Community](https://discuss.yjs.dev/t/yjs-vs-loro-new-crdt-lib/2567)
- [Yjs vs. Automerge vs. Liveblocks — Kanopy Labs](https://kanopylabs.com/blog/yjs-vs-automerge-vs-liveblocks)
