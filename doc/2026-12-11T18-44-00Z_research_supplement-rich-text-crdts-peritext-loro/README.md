# Research Supplement: Rich-Text CRDTs, Formatting Marks, and Collaborative Cursors (Track H: H34-H36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H34 Ink & Switch Peritext inline formatting marks and boundary expansion semantics, H35 Fugue non-interleaving list CRDTs vs. RGA, H36 Rust CRDT engines Loro, Automerge, and Yrs plus ephemeral presence cursors)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Plain-text sequence CRDTs handle character insertion and deletion, but collaborative documents in ID require bold/italic/link spans, comments anchored to text ranges, and live remote cursors without corrupting prose during concurrent offline edits:

1. Why do naive inline control characters break rich-text merging, and how does Peritext model formatting marks with explicit boundary expansion rules?
2. How does the Fugue list CRDT eliminate character interleaving when two offline users type sentences at the exact same cursor position?
3. How do Rust-native CRDT libraries (`loro`, `automerge`, `yrs`) compare on rich-text support, memory footprint, and ephemeral presence?

## 2. Primary Source Findings

### 2.1 Peritext Rich-Text Formatting Marks (H34)

Peritext (Ink & Switch) models rich-text formatting as separate `addMark` / `removeMark` operations anchored to stable character IDs (`start`, `end`) rather than inserting HTML-like opening/closing tokens into the character stream (see [Ink & Switch: Peritext](https://www.inkandswitch.com/peritext/)).

- **Boundary expansion semantics**: Different mark types behave differently when a user types at the boundary of a span - bold/italic marks expand to include newly typed characters after the end of a bold word (`expand: after`), whereas hyperlinks or inline comments do _not_ expand (`expand: none`) so typing after a link stays plain text.
- **Deterministic conflict resolution**: Overlapping concurrent marks of the same type (e.g., two peers setting font color) resolve deterministically via Lamport timestamps while preserving independent marks (e.g., bold plus comment) cleanly.

### 2.2 Non-Interleaving List CRDTs: Fugue (H35)

Older sequence CRDTs could interleave individual characters from two concurrent insertions at the same position (producing garbled text like `"hweolrllod"`). Fugue introduces a maximal non-interleaving tree-based list CRDT proving that concurrent forward or backward typing runs stay contiguous across arbitrary offline merges (see [The Art of the Fugue: Minimizing Interleaving in Collaborative Text Editing (arXiv:2305.00583)](https://arxiv.org/abs/2305.00583)).

### 2.3 Rust Engines: Loro, Automerge, and Yrs (H36)

Three mature Rust-core engines cover collaborative rich text with WebAssembly and native bindings:

- **Loro**: Pure-Rust CRDT implementing Fugue for text, Peritext-style rich-text marks, movable trees (for outliners/block editors), and Event Graph Walker (Eg-walker) replay for compact storage and fast time travel (see [loro-dev/loro Repository](https://github.com/loro-dev/loro)).
- **Automerge**: Rust-core JSON/rich-text CRDT with columnar compressed storage, Peritext marks, and first-class sync protocol for local-first apps (see [Automerge Project](https://automerge.org/)).
- **Yrs (Yjs in Rust)**: Rust port of Yjs with high throughput, compact binary encoding, and broad ecosystem compatibility across web editors (ProseMirror, CodeMirror, Lexical) (see [y-crdt/y-crdt Repository](https://github.com/y-crdt/y-crdt)).

## 3. Comparative Summary

| Engine    | Text Algorithm             | Rich-Text Marks       | Movable Tree          | Ephemeral Presence          |
| --------- | -------------------------- | --------------------- | --------------------- | --------------------------- |
| Loro      | Fugue + Eg-walker          | Peritext-style marks  | Built-in              | Separate ephemeral store    |
| Automerge | RGA + columnar compression | Peritext marks        | Manual / map-based    | Separate ephemeral messages |
| Yrs (Yjs) | YATA                       | Formatting attributes | Map/array composition | Awareness protocol          |

## 4. Design Takeaways for ID

1. **Anchor comments, links, and cursors to stable CRDT character IDs**: Never store byte offsets for remote cursors or annotations; bind them to stable item IDs with explicit left/right affinity so anchors survive concurrent edits cleanly.
2. **Keep presence and cursors strictly ephemeral**: Broadcast live cursors and selection ranges over an ephemeral pubsub/awareness channel rather than persisting them into the durable append-only journal.
3. **Adopt Peritext boundary expansion rules for rich-text blocks**: Configure mark schemas explicitly (`expand: after` for inline style marks, `expand: none` for links and citations) so concurrent editing matches user expectations.

## 5. References

1. [Ink & Switch: Peritext - A CRDT for Collaborative Rich Text Editing](https://www.inkandswitch.com/peritext/)
2. [The Art of the Fugue: Minimizing Interleaving in Collaborative Text Editing (arXiv:2305.00583)](https://arxiv.org/abs/2305.00583)
3. [loro-dev/loro GitHub Repository](https://github.com/loro-dev/loro)
4. [Automerge Local-First CRDT Library](https://automerge.org/)
5. [y-crdt/y-crdt (Yrs) GitHub Repository](https://github.com/y-crdt/y-crdt)

- **Boundary expansion semantics**: Different mark types behave differently when a user types at the boundary of a span - bold/italic marks expand to include newly typed characters after the end of a bold word (`expand: after`), whereas hyperlinks or inline comments do _not_ expand (`expand: none`) so typing after a link stays plain text.
  | Engine | Text Algorithm | Rich-Text Marks | Movable Tree | Ephemeral Presence |
  | --- | --- | --- | --- | --- |
  | Loro | Fugue + Eg-walker | Peritext-style marks | Built-in | Separate ephemeral store |
  | Automerge | RGA + columnar compression | Peritext marks | Manual / map-based | Separate ephemeral messages |
  | Yrs (Yjs) | YATA | Formatting attributes | Map/array composition | Awareness protocol |
