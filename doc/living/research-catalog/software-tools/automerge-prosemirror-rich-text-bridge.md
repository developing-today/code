# `@automerge/prosemirror` & Loro Rich-Text Editor Bindings

- **Slug**: `automerge-prosemirror-rich-text-bridge`
- **Category**: `software-tools`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Peritext & Rich-Text CRDT Concurrent Formatting](../topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md)
  - [ProseMirror Collaborative Editing](./prosemirror.md)
  - [ProseMirror Collab Steps Protocol](../protocols-standards/prosemirror-collab-steps.md)
  - [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)
  - [Comparing Loro 1.x vs. Automerge 3.5 for `id`](./loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md)
  - [Keyhive & Subduction Local-First E2EE](../protocols-standards/keyhive-subduction-local-first-causal-e2ee.md)

## 1. Executive Summary & Positioning

Bridging a structured DOM editor like **ProseMirror** onto a local-first **Conflict-free Replicated Data Type (CRDT)** is substantially harder than syncing plain text: ProseMirror enforces a strict tree schema (blocks, inline marks, atomic nodes) mutated via invertible `Transaction` / `Step` transforms, whereas CRDTs merge concurrent offline operations without a central ordering authority.

[`@automerge/prosemirror`](https://github.com/automerge/automerge-prosemirror) exposes Automerge's Peritext-based rich-text CRDT to ProseMirror through a concise `init(handle, ["text"])` entrypoint returning `{ schema, pmDoc, plugin }` ([Automerge ProseMirror Cookbook](https://automerge.org/docs/cookbook/rich-text-prosemirror-react/)). Its two main alternatives are **`loro-prosemirror`** (backed by Loro's Fugue + Movable Tree Rust/WASM core) and **`y-prosemirror`** (backed by Yjs's pure-JS YATA implementation). As of 2026, `y-prosemirror` remains the most battle-tested production binding, while `@automerge/prosemirror` and `loro-prosemirror` trade larger WASM payloads and pre-1.0/beta binding maturity for first-class Git-like history, Peritext mark fidelity, and Rust-native sync engines ([PkgPulse 2026 CRDT Guide](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).

## 2. Historical Evolution & Algorithmic Foundation

1. **Server-Mediated OT (`prosemirror-collab`)**: ProseMirror's native collaboration model relies on a central authority to linearize `Step` arrays and rebase unconfirmed local steps. While compact and exact for schema invariants, OT cannot cleanly merge long-lived offline branches without quadratic transform complexity or divergent rebase conflicts.
2. **Control-Character CRDT Rich Text (`y-prosemirror` / Yjs)**: Yjs encodes inline formatting via control markers inside `Y.Text` / `Y.XmlFragment`. As documented in the Ink & Switch Peritext paper ([Peritext CSCW 2022 PDF](https://www.inkandswitch.com/peritext/static/cscw-publication.pdf)), concurrent overlapping bold/unbold edits on control characters can produce formatting anomalies (such as losing bolding on adjacent spans when start/end marker counts cancel).
3. **Peritext Anchored Marks (`@automerge/prosemirror`)**: [Peritext (Litt, Lim, Kleppmann, van Hardenberg; CSCW 2022)](https://www.inkandswitch.com/peritext/) anchors `addMark` and `removeMark` operations directly to stable character `opId`s (`markOpsBefore` / `markOpsAfter`), preserving user formatting intent under arbitrary offline concurrency and distinguishing exclusive marks (e.g., text color) from multi-instance overlapping marks (e.g., inline comments).
4. **Fugue + Tree CRDTs (`loro-prosemirror`)**: Loro pairs the Fugue sequence CRDT (maximal non-interleaving for concurrent inserts at the same cursor) with rich-text spans and movable trees, bringing full history checkout/fork/revert alongside ProseMirror bindings.

## 3. Architecture & Bidirectional Bridge Mechanics

### 3.1 Lifecycle & Initialization in `@automerge/prosemirror`

- **Async Readiness Gate**: Because `@automerge/automerge-repo` loads binary columnar documents asynchronously from IndexedDB or network sync peers, applications must `await handle.whenReady()` before calling `init(handle, ["text"])`.
- **Single-Entrypoint Surface**: `init(handle, path)` returns:
  - `schema`: A ProseMirror `Schema` mapped to Automerge's supported block and inline mark definitions.
  - `pmDoc`: The initial ProseMirror `Node` materialized from the current Automerge text spans and block markers.
  - `plugin`: A ProseMirror `Plugin` that intercepts local `Transaction`s and subscribes to remote `handle` change events.

### 3.2 Dual-Direction Translation Loop

Following the bridge pattern pioneered in the [Peritext prototype](https://github.com/inkandswitch/peritext):

1. **ProseMirror -> CRDT**: When the user edits in the browser, ProseMirror produces a `Transaction` containing `ReplaceStep`, `AddMarkStep`, `RemoveMarkStep`, or `ReplaceAroundStep` transforms. The bridge translates these into Automerge `splice`, `mark`, `unmark`, and block-marker update operations inside a single `handle.change(...)` batch so the undo boundary and causal commit stay atomic.
2. **CRDT -> ProseMirror**: When remote changes merge into the Automerge document, Automerge emits incremental `Patch` records (`splice`, `mark`, `put`, `del`). The bridge converts those patches into a synthetic ProseMirror `Transaction` tagged with a bridge metadata key (to prevent echo loops) and dispatches it to `EditorView`, mapping local selections through the resulting `StepMap`.

### 3.3 Block-Node & Custom Schema Mapping Strategy (for `Super` & `id-explorer`)

Flat sequence CRDTs represent paragraphs, headings, and list items using **inline block-start markers** (object tokens embedded at specific character positions in the text sequence) rather than nested XML trees. This preserves Peritext's character-anchored inline marks across paragraph splits and joins, but imposes structural rules for custom nodes in `Super` and `pkgs/id-explorer`:

- **Inline Atomic Nodes (`[[` Wiki Links, Mentions, Inline Math)**: Model as either a zero-width/single-char object marker in the text sequence or an exclusive Peritext mark carrying a structured target ID (`{ linkTarget: "doc-uuid" }`). Using a mark preserves searchability and collaborative text edits inside the link label.
- **Code Blocks & Callouts**: Represent via a block-start marker carrying `{ type: "code_block", attrs: { language: "roc" } }` so line breaks and text inside the block remain part of the same sequence CRDT without breaking cursor selection across block boundaries.
- **Tables & Embedded Canvas/Atlas Cards**: Avoid flattening 2D tables into linear block markers; instead, store complex structured embeds (tables, Atlas cards, Kanban boards) as child Automerge/Loro Map or Tree objects referenced by a stable `embedId` inside an atomic block marker. This isolates cell-level CRDT merges from ProseMirror's inline text stream.

## 4. Comparative Matrix: Rich-Text CRDT Bindings for ProseMirror (2026)

| Dimension                       | `@automerge/prosemirror`                                    | `loro-prosemirror`                                               | `y-prosemirror` / `@tiptap/y-tiptap`                      | `prosemirror-collab` (OT)                     |
| ------------------------------- | ----------------------------------------------------------- | ---------------------------------------------------------------- | --------------------------------------------------------- | --------------------------------------------- |
| **Underlying Algorithm**        | Automerge 3.x (RGA + Peritext marks + block markers)        | Loro 1.x (Fugue text + rich spans + Movable Tree)                | Yjs 13.6.x (YATA sequence + control markers)              | Central server step-log OT                    |
| **Runtime & Bundle Size**       | Rust compiled to WASM (~1.15 MB gzipped)                    | Rust compiled to WASM (~1.5 MB gzipped)                          | Pure JavaScript (~29 KB gzipped; zero WASM init)          | Pure JavaScript (< 10 KB gzipped)             |
| **Binding Maturity**            | Beta (upstream README flags beta quality & schema subset)   | Pre-1.0 / younger ecosystem                                      | Production-mature (widely deployed in Tiptap/ProseMirror) | Production-mature (official ProseMirror core) |
| **Version History & Branching** | First-class Git-like DAG (hash, parents, fork, merge, diff) | Full history + frontier checkout/fork/revert + Shallow Snapshots | GC deletes history by default; snapshot mode disables GC  | Server-side linear step history only          |
| **Offline Multi-Day Merge**     | Native, conflict-free, Peritext intent preservation         | Native, conflict-free, Fugue non-interleaving                    | Native, conflict-free (minor concurrent mark edge cases)  | Poor (requires server linearization & rebase) |
| **Presence / Cursors**          | Ephemeral messages via `automerge-repo`                     | Ephemeral awareness via `loro-websocket`                         | Mature `y-protocols` awareness + cursor plugin            | Custom server-side selection broadcast        |

## 5. Failure Modes, Performance Bottlenecks & Trade-Offs

1. **WASM Cold-Start & Bundle Weight**: Shipping a 1.15–1.5 MB gzipped WASM binary adds noticeable parse/compile latency on mid-range mobile WebViews compared to Yjs's ~29 KB pure-JS footprint. Lazy-loading the CRDT worker and caching compiled `WebAssembly.Module` instances in IndexedDB/Service Worker is essential.
2. **Schema Divergence & Invalid ProseMirror Trees**: If two peers concurrently apply structural block changes (e.g., splitting a list item while another peer converts its parent to a blockquote), the CRDT always converges, but the materialized ProseMirror document can temporarily violate strict `Schema` content expressions unless the bridge normalizes invalid nesting deterministically on every replica.
3. **Unbounded History Growth on 50 KB+ Docs**: Because Automerge and Loro retain full causal edit history by default, documents with tens of thousands of typing operations grow proportionally to edit count rather than visible character count. Without compaction or shallow snapshots, initial load and `pmDoc` hydration degrade on large collaborative specs.
4. **Local Undo/Redo vs. Remote Edits**: ProseMirror's built-in `prosemirror-history` undoes steps in linear editor order and breaks when remote transactions interleave; CRDT-aware undo managers (tracking actor-scoped inverse operations) are required so pressing Ctrl+Z never reverts a collaborator's text.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `@automerge/prosemirror` exposes `init(handle, ["text"])` returning `{ schema, pmDoc, plugin }`, requires `handle.whenReady()`, and is documented upstream as beta-quality ([Automerge ProseMirror Cookbook](https://automerge.org/docs/cookbook/rich-text-prosemirror-react/)).
  - Peritext (CSCW 2022) formally defines `addMark` / `removeMark` anchored to character `opId`s and demonstrates specific concurrent formatting anomalies in control-character rich-text CRDTs such as Yjs ([Peritext CSCW Paper](https://www.inkandswitch.com/peritext/static/cscw-publication.pdf)).
  - Independent 2026 package measurements report gzipped bundle sizes of ~29 KB for Yjs (13.6.33, pure JS), ~1.15 MB for Automerge (3.5.0, WASM), and ~1.5 MB for Loro (1.20.0, WASM), with both Automerge and Loro ProseMirror bindings still pre-1.0/beta ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
- **Vendor Claims (Requires Workload-Specific Verification)**:
  - Automerge 3.0 release notes report up to **100x lower memory usage** and faster document loading compared to Automerge 2 via rewritten columnar internals ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
- **Speculation & Open Benchmarks**:
  - Exact p95 keystroke latency, heap peak, and initial hydration time on 50 KB+ rich-text documents with 10,000+ edits across `@automerge/prosemirror`, `loro-prosemirror`, and `y-prosemirror` inside `pkgs/id-explorer` have not yet been measured locally and should be benchmarked on a synthetic edit trace before committing to a single binding for `Super`.

## 7. Cross-Platform, Wasm & Android Implications

- **Browser (`pkgs/id-explorer`)**: Running Automerge or Loro WASM inside a dedicated Web Worker keeps CRDT binary decoding and sync off the main UI thread, sending only minimal ProseMirror `Step` diffs across `postMessage` to keep 60/120 fps typing latency.
- **Android / Native Clients**: Because both Automerge and Loro are implemented in Rust, native Android (Kotlin/Compose via UniFFI) and desktop shells can link the exact same Rust CRDT core without paying WASM overhead, while sharing the identical wire format with browser ProseMirror views.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`pkgs/id-explorer`, `#20785`)**: `pkgs/id-explorer` already ships `prosemirror-collab` and `prosemirror-schema-basic` with `[[` wiki autocomplete and Atlas embeds. Keeping `prosemirror-collab` for online single-authority sessions while prototyping `@automerge/prosemirror` (or `loro-prosemirror`) behind a clean adapter interface lets `id` migrate toward offline-first CRDT vaults without rewriting ProseMirror UI plugins.
- **`Super`**: Collaborative specs and runbooks in `Super` benefit directly from Peritext's concurrent formatting fidelity and Git-like document branching/diffing—provided custom block nodes (tables, Atlas embeds, code blocks) use the child-object `embedId` isolation pattern above.
- **`Fleet` & `Launchpad`**: Background `Fleet` agents editing shared markdown/rich-text specifications concurrently with human operators can apply structured CRDT operations via Rust (`automerge` / `samod` or `loro`) without risking server OT rebase rejections or clobbering human inline formatting.
- **`Roc`**: Structured documentation editors or interactive notebooks embedding `Roc` code blocks can treat each code cell as a typed block marker backed by a plain-text CRDT, keeping compiler diagnostics anchored to stable character IDs rather than drifting byte offsets.

## 9. Primary Citations

- [`@automerge/prosemirror` Repository — GitHub](https://github.com/automerge/automerge-prosemirror)
- [Automerge ProseMirror & React Cookbook — Automerge Docs](https://automerge.org/docs/cookbook/rich-text-prosemirror-react/)
- [Peritext: A CRDT for Rich-Text Collaboration — Ink & Switch (Nov 2021)](https://www.inkandswitch.com/peritext/)
- [Peritext: A CRDT for Collaborative Rich Text Editing — PACM HCI / CSCW 2022 PDF](https://www.inkandswitch.com/peritext/static/cscw-publication.pdf)
- [Peritext Prototype & ProseMirror Bridge — GitHub (`inkandswitch/peritext`)](https://github.com/inkandswitch/peritext)
- [Yjs vs Automerge vs Loro: CRDT Libraries 2026 — PkgPulse (Apr 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
- [System Design: Real-Time Collaborative Editor — Cracking Walnuts (Mar 2026)](https://crackingwalnuts.com/post/collaborative-editor-system-design)
- [History of CRDTs (2026): Lamport to Yjs, Automerge, Peritext — Taskade (May 2026)](https://www.taskade.com/blog/crdt-history)
