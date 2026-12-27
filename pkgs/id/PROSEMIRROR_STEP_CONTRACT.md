# Collaborative ProseMirror step compatibility contract

This document pins the TypeScript compatibility target and records the
implemented Rust-native collaboration validator in
[`pkgs/id/crates/id-web/src/collab_steps.rs`](crates/id-web/src/collab_steps.rs),
plus the roadmap for graph-native block persistence using
[`pkgs/id/crates/id-store/src/note_blocks.rs`](crates/id-store/src/note_blocks.rs)
(issues `#1618`, `#28275`).

## Oracle and corpus

The oracle is the TypeScript ProseMirror implementation used by the editor:
`pkgs/id/web/src/editor.ts` defines `richSchema`, `rawSchema`, and
`getSchema`; `pkgs/id/web/package.json` pins `prosemirror-model` and
`prosemirror-transform`. The checked-in corpus at
`pkgs/id/web/src/test-fixtures/prosemirror-step-corpus.json` is generated from
`pkgs/id/web/` by
`bun run src/test-fixtures/generate-prosemirror-step-fixtures.ts`
(`pkgs/id/web/src/test-fixtures/generate-prosemirror-step-fixtures.ts`) from
those schemas and `Transform`, then checked by
`pkgs/id/web/src/prosemirror-step-corpus.test.ts`.
For each accepted case, the oracle is the exact resulting document JSON after
applying steps in order. For each rejected case, the oracle is rejection at
the first invalid step; no later step is applied and no partial document is
committed.

## Implemented Rust contract (`collab_steps.rs`)

- **Modes and schemas**: Modes `rich`, `markdown`, and `plain` use
  `richSchema` (`RICH_NODES` — 22 node types, `RICH_LEAVES` — 6 leaf types,
  `RICH_MARKS` — 5 mark types: `link`, `em`, `strong`, `code`,
  `strikethrough`); `raw` uses `rawSchema` (`doc`, `text`, `code_block`, with
  no marks or leaf nodes). `media` and `binary` are not editable modes
  (`StepSchema::for_mode` returns `None`) and reject all edits.
- **All 8 supported ProseMirror step types** — validated structurally in
  `check_step` and applied sequentially against the server's `DocModel` token
  representation in `apply_step_in_doc` / `check_steps_in_doc`:
  1. `replace` (`ReplaceStep`) — integer `from` ≤ `to` within document size,
     schema-checked `slice` with valid `openStart`/`openEnd` depths.
  2. `replaceAround` (`ReplaceAroundStep`) — ordered integer positions
     `from` ≤ `gapFrom` ≤ `gapTo` ≤ `to`, valid `insert` ≤ slice size, flat gap
     and content-fit checks.
  3. `addMark` (`AddMarkStep`) — integer `from` ≤ `to` and schema-checked
     `mark`.
  4. `removeMark` (`RemoveMarkStep`) — integer `from` ≤ `to` and schema-checked
     `mark`.
  5. `addNodeMark` (`AddNodeMarkStep`) — valid non-text node position and
     schema-checked `mark`.
  6. `removeNodeMark` (`RemoveNodeMarkStep`) — valid non-text node position and
     schema-checked `mark`.
  7. `attr` (`AttrStep`) — valid non-text node position, attribute name, and
     declared type checks (e.g. numeric `heading.level` / `ordered_list.order`,
     string `image.src`).
  8. `docAttr` (`DocAttrStep`) — valid attribute name; preserves document size
     and token structure.
- **Schema, content-expression, mark, and attribute enforcement**:
  - Container nodes may hold only child types admitted by `editor.ts` content
    expressions.
  - Slice `openStart` / `openEnd` depths are bounded against `Slice.maxOpen`
    and must align with the join depths in the evolving document.
  - `code_block` declares `marks: ""` in both schemas, so marked text inside
    code blocks is rejected.
  - Required and typed attributes are validated in both step fields and slice
    nodes: `link` requires string `href` and optional `string | null` `title`;
    `image` requires string `src`; `heading.level` and `ordered_list.order`
    require numbers when present.
- **Transactional batch acceptance (`collab.rs`)**:
  - `collab.rs` invokes `check_steps_in_doc(schema, &doc_model.1, steps)` before
    mutating `doc_model`, `content_size`, `steps`, or `version`.
  - Any unknown step type, malformed JSON, schema violation, invalid position,
    or failed token-model application rejects the entire batch atomically. No
    prefix is persisted, acknowledged, or broadcast.
- **Resource bounds**:
  - `MAX_NODE_DEPTH = 128` in `pkgs/id/crates/id-web/src/collab_steps.rs` bounds
    recursive slice/document traversal on hostile input.
  - `MAX_STEPS_PER_MESSAGE = 1_000` in `pkgs/id/crates/id-web/src/collab.rs`
    (matching `pkgs/id/web/src/collab-step-budget.ts`).
  - `MAX_STEPS_MESSAGE_BYTES = 1024 * 1024 - 4096` (1 MiB minus 4 KiB) of
    encoded step payload in `pkgs/id/web/src/collab-step-budget.ts`, mirroring
    the server frame cap `MAX_FRAME_BYTES` (`1024 * 1024`) in
    `pkgs/id/crates/id-core/src/frames.rs`.

## Graph-native block persistence roadmap (`note_blocks.rs` → `collab.rs`)

Today, `pkgs/id/crates/id-web/src/collab.rs` validates steps against a JSON
`DocModel` and persists step lists and checkpoint snapshots, while the
graph-native block content model already exists independently in
[`pkgs/id/crates/id-store/src/note_blocks.rs`](crates/id-store/src/note_blocks.rs)
(`BlockTree`, `BlockId`, `BlockKind`, `TombstoneSet`, `BlockAnchor`,
`BlockMove`, `BLOCK_CONTENT_MEDIA_TYPE = "application/vnd.id.note-blocks+postcard"`,
`MAX_BLOCK_DEPTH = 64`, `MAX_BLOCK_TREE_BYTES = 4_194_304`). `note_blocks.rs`
is **not yet wired into `collab.rs`**. Per-block byte bounds in `note_blocks.rs` also enforce `MAX_BLOCK_ID_BYTES = 64` and `MAX_BLOCK_TEXT_BYTES = 65_536`.

Planned integration sequence:

1. **Bijective doc ↔ block mapping**: define a deterministic projection
   between ProseMirror `doc` nodes (`richSchema` / `rawSchema`) and
   `note_blocks::BlockTree`, assigning stable NFC `BlockId`s scoped to each
   note and respecting `MAX_BLOCK_DEPTH = 64` (rejecting or flattening deeper
   trees at checkpoint time).
2. **Tombstoned ID lineage**: derive and carry `TombstoneSet` across
   collaborative checkpoints (`TombstoneSet::derive`) so deleted block IDs are
   never reused across sessions or offline merges.
3. **Checkpoint/revision blob persistence**: encode collaborative checkpoints
   as `DocumentRef` blobs carrying `BLOCK_CONTENT_MEDIA_TYPE` via
   `BlockTree::to_bytes` / `BlockTree::from_bytes`, keeping note identity,
   permissions, and revision lineage at the note level (invariant 1 of `#5839`).
4. **Anchor stability across live edits**: wire `resolve_anchor` and
   `BlockMove` so block-level links, comments, and transclusions survive
   reordering and text edits performed through the 8 validated ProseMirror step
   types.
5. **Corpus & replay verification**: add parity tests confirming that replaying
   accepted step batches into a ProseMirror doc and projecting to `BlockTree`
   matches direct block persistence and leaves rejected batches completely
   inert (version, storage, tombstones, broadcast, and acknowledgement
   unchanged).
