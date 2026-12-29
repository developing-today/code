# Peritext & Rich-Text CRDT Concurrent Formatting

- **Slug**: `peritext-rich-text-crdt-concurrent-formatting`
- **Category**: `topics-concepts`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [`@automerge/prosemirror` & Loro Rich-Text Editor Bindings](../software-tools/automerge-prosemirror-rich-text-bridge.md)
  - [ProseMirror Collaborative Editing](../software-tools/prosemirror.md)
  - [ProseMirror Collab Steps Protocol](../protocols-standards/prosemirror-collab-steps.md)
  - [CRDTs vs. Operational Transform](./crdts-vs-operational-transform.md)
  - [Keyhive & Subduction Local-First E2EE](../protocols-standards/keyhive-subduction-local-first-causal-e2ee.md)

## 1. Executive Summary

Plain-text CRDTs (RGA, YATA, Fugue, Eg-walker) converge reliably on character sequences, but **rich-text collaborative editing** introduces a much harder class of intent-preservation problems: concurrent overlapping formatting spans (bold + italic, bold vs. unbold), text inserted directly at formatting boundaries, and non-expanding annotations (hyperlinks, inline comments). Ink & Switch's **Peritext** algorithm (published at CSCW 2022 / PACM HCI) solves this cleanly by storing inline formatting as separate **`addMark` / `removeMark` operations anchored to immutable character IDs** rather than embedding formatting markers into the character sequence itself ([Ink & Switch — Peritext](https://www.inkandswitch.com/peritext/)).

Peritext's model now powers **Automerge's native rich-text marks** (`@automerge/prosemirror`) and **Loro's rich-text spans**, directly informing how `Super` bridges ProseMirror's document model with local-first offline-capable CRDT sync.

## 2. How Peritext Preserves Author Intent

Per the [Ink & Switch Peritext paper](https://www.inkandswitch.com/peritext/):

1. **Decoupled Character Sequence & Mark Ops**: The underlying text remains a standard character-ID CRDT. Inline formatting is represented as independent `addMark(start, end, type, value)` and `removeMark(start, end, type)` operations referencing character boundaries (`before(charID)` or `after(charID)`).
2. **Coexisting vs. Conflicting Marks**:
   - Orthogonal marks (Alice bolds `"fox"`, Bob italicizes `"fox"`) both remain active in the character's active op-set → `"fox"` becomes **bold italic**.
   - Conflicting marks on the same attribute (e.g., two different highlight colors, or Alice unbolds `"fox jumped"` while Bob concurrently bolds `"jumped"`) are resolved deterministically by Lamport timestamp / causal ordering over the active op-set at each character.
3. **Boundary Expansion Rules**: Typing at the edge of a span behaves differently by mark type:
   - **Bold / Italic**: Expanding at the _end_ boundary (typing right after a bold word continues in bold) but not before the _start_ boundary—matching Microsoft Word, Google Docs, and Apple Pages behavior.
   - **Links / Comments**: Non-expanding on both boundaries so typing after a hyperlink does not accidentally extend the URL ([Peritext](https://www.inkandswitch.com/peritext/), [Collaborative Rich Text Analysis, Sep 2026](https://holtwick.de/blog/collaborative-rich-text)).
4. **Avoiding Inline-Control-Character Anomalies**: Embedding start/end formatting tokens directly into the text CRDT (as earlier Markdown-like or inline-marker approaches did) produces broken interleaving when two users concurrently bold overlapping ranges (`"The fox"` and `"fox jumped"`). Peritext's active op-set sweep eliminates these unmatched-tag anomalies and makes version diffs straightforward.

## 3. Peritext (Automerge / Loro) vs. Yjs `Y.XmlFragment` vs. ProseMirror Central OT

| Dimension                        | Peritext (Automerge / Loro)                     | Yjs (`y-prosemirror`)                                | Central OT (`prosemirror-collab`)       |
| -------------------------------- | ----------------------------------------------- | ---------------------------------------------------- | --------------------------------------- |
| **Offline / P2P Merge**          | First-class, deterministic convergence          | First-class, fast in-memory                          | Requires central authority to rebase    |
| **Overlapping Concurrent Marks** | Clean active op-set sweep; no unmatched tags    | Known edge-case anomalies on overlapping bold/unbold | Serialized by server step order         |
| **Boundary Expansion Config**    | Per-mark-type (`before`/`after`/`both`/`none`)  | Implicit in `Y.Text` attributes                      | Handled locally by editor before rebase |
| **ProseMirror Binding Maturity** | `@automerge/prosemirror` is beta; schema subset | `y-prosemirror` is widely deployed                   | First-party ProseMirror reference       |

## 4. Failure Modes & Integration Gotchas

1. **Tombstone-Boundary Ambiguity**: As noted in the [Peritext paper](https://www.inkandswitch.com/peritext/), if a mark boundary is anchored to a deleted character (tombstone) and another user concurrently inserts text at that exact position, the new text can land on either side of the tombstone, occasionally producing unexpected formatting that requires manual touch-up.
2. **ProseMirror Schema Subset Constraint**: `@automerge/prosemirror` ([GitHub](https://github.com/automerge/automerge-prosemirror)) requires using a specific ProseMirror schema subset mapped to Automerge's rich-text schema and initializing ProseMirror _from_ an already-loaded `DocHandle` via `init(handle, ["text"])`; arbitrary nested custom ProseMirror block nodes (tables, complex callouts) need explicit block-marker encoding.
3. **Undo/Redo Scope**: Standard ProseMirror `history()` undoes remote edits if wired naively; collaborative rich-text requires CRDT-aware local-only undo managers.

## 5. Cross-Platform, Wasm & Android Implications

- **Shared Rust Core (`automerge` / `loro`)**: Because both Automerge and Loro implement Peritext-style marks in Rust compiled to Wasm (browser) and native ARM64 (Android/iOS), mobile and desktop clients converge on identical rich-text formatting without duplicating Peritext's op-set sweep in Swift/Kotlin/JS.
- **Inspectable Diffs**: Peritext's explicit `addMark`/`removeMark` ops allow computing clean "what formatting changed since version X" diffs for async review workflows.

## 6. Concrete Relevance to `developing-today/code`

- **`Super` Collaborative Docs**: Where `Super` needs offline-first rich text with ProseMirror, Peritext-backed marks (Automerge or Loro) avoid `prosemirror-collab`'s central-authority requirement while preventing overlapping-format corruption.
- **Explicit Mark Expansion Table**: Define a static mark-expansion registry in `Super` (`bold`/`italic`/`code`: expand-after; `link`/`comment`/`mention`: expand-none) so web and mobile editors share identical cursor-edge behavior.

## 7. Primary Citations

- Ink & Switch (CSCW 2022 / PACM HCI), [Peritext: A CRDT for Rich-Text Collaboration](https://www.inkandswitch.com/peritext/)
- GitHub (`automerge/automerge-prosemirror`), [Automerge ProseMirror Bindings](https://github.com/automerge/automerge-prosemirror)
- Automerge Docs, [ProseMirror + React + Automerge Rich-Text Cookbook](https://automerge.org/docs/cookbook/rich-text-prosemirror-react/)
- Dirk Holtwick (Sep 20, 2026), [Collaborative Rich Text & Peritext Boundary Expansion Trade-Offs](https://holtwick.de/blog/collaborative-rich-text)
