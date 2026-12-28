# Track A Supplement (A58-A60): Movable Tree CRDTs & Fractional Indexing for Hierarchical Documents

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Core Architecture, Data Model, CRDTs & Local-First) -- `A58`, `A59`, `A60`
- **Created**: 2026-12-12T03:51:00Z

## 1. Scope & Motivation

Collaborative workspaces in ID require hierarchical trees -- nested document folders,
block outlines, and canvas layer groups -- where multiple offline peers may concurrently
re-parent and reorder nodes. Naive last-write-wins parent pointers can easily create
cycles (peer A moves X under Y while peer B moves Y under X) or split a node across two
parents. Movable tree CRDTs guarantee strong eventual consistency while preserving the
tree invariant (acyclic, single parent per node).

## 2. Replicated Tree Move & Sibling Ordering Trade-Offs (`A58`)

| Mechanism                           | Role in Replicated Trees                                                           | Strengths                                                           | Trade-Offs                                                                                          |
| ----------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| **Kleppmann et al. Move Operation** | Resolves concurrent cross-level re-parenting without cycles                        | Guarantees acyclic tree invariant across arbitrary concurrent moves | Requires deterministic total ordering of move ops and undo/redo log replay on out-of-order delivery |
| **Fractional Indexing**             | Orders sibling nodes under the same parent (`moveBefore()` / `moveAfter()`)        | Simple representation; avoids complex cross-tree position metadata  | Can exhibit interleaving under concurrent sibling insertions at identical boundaries                |
| **Movable List CRDT**               | Alternative ordered sibling sequence (Kleppmann's _Moving Elements in List CRDTs_) | Eliminates fractional-index interleaving for flat lists             | Higher structural complexity when combined with cross-parent tree moves                             |

Primary references:

- Movable tree CRDTs and Loro's implementation: https://loro.dev/blog/movable-tree
- Loro Tree CRDT tutorial (`LoroTree`, `moveAfter()`, `moveBefore()`, node `Map` data): https://loro.dev/docs/tutorial/tree

## 3. Composing Node Metadata with Nested Containers (`A59`)

In Loro's `LoroTree` model, each `LoroTreeNode` is associated with a dedicated child
`Map` container (`node.data`) rather than cramming arbitrary attributes into the tree
structure itself:

- **Decoupled Structure vs. Payload**: Re-parenting a folder or outline block modifies
  only the tree parent/order metadata without duplicating or conflicting with concurrent
  edits to `node.data` fields (such as title, tags, or nested sub-containers like a
  `LoroList`).
- **Ergonomic Reordering APIs**: Combining the cycle-free move algorithm with
  Fractional Indexing allows applications to expose direct `moveBefore()` and
  `moveAfter()` operations for drag-and-drop hierarchies.

## 4. Design Recommendations for ID Hierarchies (`A60`)

1. **Use a Cycle-Free Move CRDT for Document Trees**: Never model collaborative folder
   or block-outline hierarchies with independent per-node `parent_id` LWW registers;
   adopt a Kleppmann-style move log so concurrent cross-moves converge without cycles.
2. **Keep Node Payloads in Associated Child Maps**: Separate structural tree operations
   (create, move, delete) from per-node attributes so renaming a node never races with
   moving it across parents.
3. **Bound Fractional-Index Key Growth**: When using Fractional Indexing for sibling
   order, monitor key length under heavy drag-and-drop churn and apply deterministic
   jitter/tie-breaking by peer ID.
   | Mechanism | Role in Replicated Trees | Strengths | Trade-Offs |
   | --- | --- | --- | --- |
   | **Kleppmann et al. Move Operation** | Resolves concurrent cross-level re-parenting without cycles | Guarantees acyclic tree invariant across arbitrary concurrent moves | Requires deterministic total ordering of move ops and undo/redo log replay on out-of-order delivery |
   | **Fractional Indexing** | Orders sibling nodes under the same parent (`moveBefore()` / `moveAfter()`) | Simple representation; avoids complex cross-tree position metadata | Can exhibit interleaving under concurrent sibling insertions at identical boundaries |
   | **Movable List CRDT** | Alternative ordered sibling sequence (Kleppmann's _Moving Elements in List CRDTs_) | Eliminates fractional-index interleaving for flat lists | Higher structural complexity when combined with cross-parent tree moves |
