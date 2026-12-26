# Research Supplement: CRDT Compression, Item Coalescing, and Tombstone GC (Track H: H37-H39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H37 Automerge 2.0 columnar run-length and delta compression for durable CRDT history, H38 Yjs YATA item coalescing, tombstone garbage collection, and state-vector sync trade-offs, H39 memory footprint, load latency, and periodic compaction boundaries for long-lived collaborative documents)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Naive operation-based or state-based CRDT implementations store one heap object per character insertion, causing memory bloat and multi-second load times after tens of thousands of edits. Both Automerge and Yjs solved this through aggressive structural compression, yet with distinct trade-offs:

1. How does Automerge 2.0's columnar binary format compress full causal edit histories while keeping random-access document loads fast?
2. How does Yjs coalesce sequential edits and garbage-collect deleted tombstones, and what happens to offline merge safety when GC is enabled?
3. Where should ID draw the boundary between preserving full audit history and compacting checkpoints for long-lived collaborative journals?

## 2. Primary Source Findings

### 2.1 Automerge 2.0 Columnar Binary Encoding (H37)

Automerge stores document changes and full document snapshots in a columnar binary format where fields of the same kind (actor IDs, Lamport timestamps, operation types, key names, UTF-8 payloads) are grouped into contiguous columns and encoded with LEB128 varints, delta encoding, and run-length encoding (RLE) (see [Automerge Binary Document Format](https://automerge.org/automerge-binary-format-spec/) and [Automerge 2.0 Architecture](https://automerge.org/blog/automerge-2/)).

- **Why columnar beats row-wise**: Sequential typing by one author produces runs of monotonically increasing counters (+1 delta) and identical actor IDs, collapsing thousands of individual character operations into a few bytes per run while retaining complete time-travel history (see [automerge/automerge Repository](https://github.com/automerge/automerge)).
- **Read/load acceleration**: Keeping the live in-memory representation close to a B-tree of compressed columnar chunks avoids expanding every historical character into an individual heap allocation on load.

### 2.2 Yjs YATA Item Coalescing and Tombstone GC (H38)

Yjs represents shared types as doubly linked lists of `Item` structs under the YATA conflict-resolution algorithm, but merges contiguous single-character insertions from the same client into a single run `Item` containing a string slice, splitting the item only when a concurrent edit or deletion targets the middle of the run (see [Yjs Repository](https://github.com/yjs/yjs) and [Yjs Document Updates](https://docs.yjs.dev/api/document-updates)).

- **Tombstone garbage collection**: When `gc: true` is enabled, Yjs replaces deleted item payloads with minimal `GC` structs that keep only `(clientID, clock, length)` metadata needed to preserve causal ordering while dropping the deleted text bytes.
- **Snapshot trade-off**: Enabling GC shrinks document size dramatically, but disables restoring exact historical snapshots prior to the GC point; applications requiring full audit replay must disable GC or archive periodic immutable snapshots externally.

### 2.3 Memory Footprint and Compaction Boundaries (H39)

Long-lived documents (e.g., team wikis, canvases, or multi-year chat logs) accumulate incremental update blobs that degrade startup latency if replayed one by one from disk:

- **Two-tier storage**: Append small incremental updates to a write-ahead log during active sessions, then periodically fold batches into a single compacted document snapshot (preserving causal metadata) once update count or byte ratio crosses a threshold.
- **Explicit history epochs**: For append-heavy collaborative spaces that outgrow single-document RAM budgets, segment into time-bounded or section-bounded sub-documents rather than relying on unbounded single-CRDT growth.

## 3. Design Implications for ID

| Concern                 | Recommended Default for ID                                                                        | Trade-Off / Guardrail                                                             |
| :---------------------- | :------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------- |
| On-disk format          | Prefer columnar RLE/delta-compressed snapshots over raw JSON op-logs                              | Keeps storage overhead near raw document size even with edit history              |
| Tombstone GC            | Default to retaining causal tombstones for audit-critical docs; allow GC on ephemeral scratchpads | Never run destructive GC when peers may still sync against historical checkpoints |
| Incremental persistence | Append small delta updates; compact to a fresh snapshot after N deltas                            | Run compaction off the UI/event-loop thread and atomically swap snapshot refs     |
| Scale ceiling           | Split large workspaces into addressable sub-documents or blocks                                   | Prevents a single hot document from dominating client memory and load time        |

## 4. Open Questions and Follow-Up Hooks

- Should ID's journal layer expose a standardized `compact_deltas()` threshold (e.g., every 256 updates or 2x snapshot-to-live-size ratio) across CRDT-backed docs?
- How should ID surface "history truncated / compacted" markers in the UI if a workspace enables tombstone GC for storage savings?

## 5. Primary Sources

1. [Automerge Binary Document Format Specification](https://automerge.org/automerge-binary-format-spec/)
2. [Automerge 2.0 Architecture Blog](https://automerge.org/blog/automerge-2/)
3. [Automerge Repository](https://github.com/automerge/automerge)
4. [Yjs Document Updates Documentation](https://docs.yjs.dev/api/document-updates)
5. [Yjs Repository](https://github.com/yjs/yjs)
   | Concern | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | On-disk format | Prefer columnar RLE/delta-compressed snapshots over raw JSON op-logs | Keeps storage overhead near raw document size even with edit history |
   | Tombstone GC | Default to retaining causal tombstones for audit-critical docs; allow GC on ephemeral scratchpads | Never run destructive GC when peers may still sync against historical checkpoints |
   | Incremental persistence | Append small delta updates; compact to a fresh snapshot after N deltas | Run compaction off the UI/event-loop thread and atomically swap snapshot refs |
   | Scale ceiling | Split large workspaces into addressable sub-documents or blocks | Prevents a single hot document from dominating client memory and load time |
