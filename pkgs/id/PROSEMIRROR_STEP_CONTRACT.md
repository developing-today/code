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

## Graph document records (#32506)

This is the design contract for [the four graph records](web/src/test-fixtures/collab-graph-v1.schema.json)
from [#32505 D2](https://github.com/developing-today/code/issues/32505).
The schema describes decoded fields for interchange and fixtures. Existing
p2panda headers, MessagePack frames, graph files and signed changelog entries
keep their own codecs. Graph IDs use the canonical
`content/raw-blake3-256.<64 lowercase hex digits>` form. Native operation
IDs, author keys and node IDs use 32 bytes shown as lowercase hex. Reject
unknown fields and duplicate keys. Only project exactly representable
integers to JSON. Never round a native counter. Schema validation
alone confers no authority.

### Private host and local lookup

Select one private collection per authenticated local principal. Keep the
[document log](crates/id-store/src/collab_graph.rs) in `collab.redb` at
its root. The store does not apply a remote principal's grants. The host
must select the collection and check access before serving any data.
The local CLI refuses group documents pending membership checks.

Use [the editor adapter](web/src/collab-graph.ts) with a trusted
`GraphHost` and explicit enablement. The native
[session bridge](crates/id-web/src/collab/graph.rs) requires an independent
authorization check, the signed note creation and revision records, and
the pinned full editor transform. Keep one bridge per session. The caller
owns the author key and signs a position before durable acceptance. Send
the original MessagePack frame and the signed header together to the host.
Only publish an acknowledgement after acceptance. A failure while writing
the acknowledgement cannot roll back an accepted operation.

For namespace documents, call
[`GraphStore::bind_document`](src/graph/document.rs) with the verified
document ID and the namespace signer. Only the descriptor and the signed
association enter the portable collection. The raw editor state and
author log stay in the document store. After closing the writer, read
the same local collection by exact ID or by publisher key and path.

```sh
id cat --document-store "$collection" --document-key "$note_owner" "$doc"
id cat --document-store "$collection" --document-key "$note_owner" --document-owner "$publisher" notes/team
id cat --document-store "$collection" --document-key "$note_owner" --document-head "$revision" "$doc"
```

Pin the trusted note owner's public key separately from the alias signer.
The note signature verifies the revision. Local filesystem permissions
and the host's per-principal collection provide read access. Knowing a
public key does not grant access to the host. Unverified imported
projections stay unavailable even when their content hash matches.

The output is the verified checkpoint's exact UTF-8 PM JSON with no added
newline. Pending steps require session catch-up. A signed name with several
winning bindings is ambiguous. A document with several heads requires a
revision pin or explicit merge. A failed read never falls back to the
ordinary file or network resolver.

The integration checks exchange a synthetic two-step edit between the real
editor and Rust host. The producer and consumer use fresh paths within one
runner. `ID_PM_FOLD_CLI` selects a test-only pinned process. No route
executes a process named by the editor or a remote peer. The host's
identity credentials and note authorization are fixtures in these tests.

### 1. Descriptor

Initialize the note with its first PM checkpoint and retain the signed
`note.create` ID as `origin`. This makes equal initial documents distinct.
A scoped note needs its access policy at creation. Use the
[`create_with_access` semantics](crates/id-store/src/note_checkpoints.rs)
so an incomplete ingest cannot temporarily grant public access. Enforce
the classification ceiling before projecting metadata or serving bytes.
The [node range sync](crates/id-events/src/event_sync.rs) serves the whole
store by default. A scoped record needs an authorized replication path
before the node exposes it to peers.

Encode `id.collab.descriptor/v1` as compact UTF-8 JSON in the order
`schema, origin, owner, mode, editor, classification`. The owner fields are
`kind, id`. Use the stable namespace genesis graph ID (#32488) or the group
graph ID. A user namespace cannot exceed private. The editor fields are
`schema, build`, with the exact editor build graph ID. The schema comes
from [`getSchema`](web/src/editor.ts) in the pinned editor build. Store the
bytes as a [graph file](../id-explorer/graph/pack.mjs) with format `record`,
label equal to the schema string and empty sources. The graph file descriptor
ID is `doc`. Its digest excludes aliases, changing heads and session state.

A signed #32434 name binds to `doc`. Resolve both a name and a pinned ID
through this same descriptor, then follow only authorized, verified heads.
Keep the descriptor ID, note ID, revision ID and PM blob hash distinct.
Preserve an older binding when a name moves. A stale edit forks from its
declared parent. Only an explicit merge can join heads, as in
[`fold_notes`](crates/id-store/src/notes.rs).

### 2. Snapshot

The checkpoint references the complete PM JSON and the signed revision
carrying its [`DocumentRef`](crates/id-store/src/documents.rs). The initial
head equals `origin`, with no parents. Later heads name their parent revision
IDs. A checkpoint through a batch records its session, inclusive sequence,
operation ID and resulting PM version. To resume folding, start with the next
sequence and require its base version to equal that version.

Use the saved editor state's `doc.toJSON()` and the existing
[`.pm.json` encoder](crates/id-web/src/routes/file_handlers.rs)
(`convert_doc_to_bytes`, rich branch). In the pinned Rust build that is
`serde_json::to_vec_pretty` over a JSON value, with recursively ordered map
keys, two spaces, LF and no trailing newline. Hash those exact bytes with
BLAKE3. The snapshot ID is that whole-content hash in graph spelling.
Compare the digest bytes with the editor's graph-mode `NewVersion` hash.
The save response's `document_id` names a signed event. It cannot substitute
for the blob hash.

Legacy Markdown, plain and raw saves export text. Preserve those exports
and their original hashes separately. The graph checkpoint needs the PM
representation even for those modes. Reparsing a text export can lose
information. A graph save must emit the PM snapshot hash to satisfy #32506.
Small snapshots stay flat. Large ones reference the #32483 two-level
content-defined chunk manifest. Check the file's length, manifest, each
complete chunk and the assembled digest before using the checkpoint.

### 3. Step batch

An accepted `[1, version, steps, clientID]` frame from
[`collab.ts`](web/src/collab.ts) supplies the MessagePack body. Retain the
exact bytes. A batch is one p2panda operation signed by its author. Verify
the signed header and body commitment through the
[event store](crates/id-events/src/event_store/mod.rs). The author log
position and backlink follow p2panda. In the document's author history
retain those links even across interleaved writes by other authors.

The signed extension binds the document, classification, session ID, host,
session sequence, previous session operation, base version, step count and
authority evidence. The operation ID derives from the signed header.
The actor key comes from that header. The numeric editor client ID is only
a rebasing token. A host cannot sign as the editor. Verify authority at
that point in the log, including membership, revocations and narrowed grants.
The `authority` graph ID pins that evidence. The host and document must
match the admitted session. The first frame starts from its `initialHead`
and `initialVersion`. An external save that resets the PM version needs a
new opening point so the fold cannot splice two histories.
The author must sign the assigned position before the host accepts it.
Neither client ID nor possession of a socket provides this evidence.

- Session sequence starts at zero and advances once per accepted batch.
  Its first predecessor is null. Each later predecessor is the preceding
  operation ID, including across author changes. PM versions advance by
  **step count**. Author sequence, session sequence, changelog sequence
  and PM version are independent.
- Check the 1,048,576-byte frame limit and the
  [1,044,480-byte step budget](web/src/collab-step-budget.ts) separately.
  Enforce 1–1,000 steps and recompute lengths from the original frame.
  The step budget counts the encoded steps, excluding array and frame
  framing. Reject duplicate fields, trailing data, overflow and any
  inconsistency with the signed header.
- A private group uses DCGKA by default (#32510). Other tiers may opt in.
  The p2panda header commits to the original editor frame. A second author
  signature binds that header to the ciphertext bundle. Cleared readers
  verify the frame after decryption. A relay can check signatures and order
  without getting plaintext. Retain classification restrictions even on
  group metadata and on the session roster.
- Under [the document's version lock](crates/id-web/src/collab.rs), require
  the current base, stage the whole batch with `check_steps_in_doc` and
  apply to the full PM state using the pinned semantics above. The current
  validator covers eight step kinds. Its token model alone cannot emit the
  editor's byte-exact PM JSON. Commit the operation and resulting head
  before acknowledgment or broadcast. Refusal of any step commits nothing.
  A duplicate ID reuses the recorded outcome. A conflicting operation at
  one position is evidence to retain and report.

#### Private group editor and relay

The private host synchronizes its group event store and signed access
history before opening the editor. Use `SignedGroup::join_access` for
the authenticated target and current edit permission. Only a local
endpoint with the matching device keys can open the session. Check the
directory head and signed roster again after role or membership changes.
On removal, immediately abort the affected editor and distribute the
verified DCGKA removal controls before continuing on other devices.

Use `openPrivateGroupEditor` with a trusted local replica. Bind its
`join` callback to those checks and its initial snapshot to an independently
authenticated opening. The host's send callback signs and encrypts the
editor's exact frame. Return the authenticated batch only after successful
retention. The receive callback must decrypt and verify the next packet
with `SignedGroup::receive` before returning its batch and frame. Refresh
the editor on a role change. Abort its signal on revocation or session
loss. The ordinary editor and plaintext checkpoint paths still reject
private group documents.

Use one host-owned `OpaqueRelay` database per document. The host supplies
a byte ceiling for retained wire packets and conflicting signed headers.
`retain_packet` checks the writing account, actual signatures, roster,
opening and both positions. Exact retries reuse the stored outcome.
`relay_packet` rechecks the live reader and returns ciphertext only.
An independently authorized auditor can call `audit` with the original
admission pins and signed history after removal. The storage node needs
no account keys. The relay cannot validate a PM fold, reconstruct a
private snapshot or distribute group keys. Keep its metadata private.

The signed membership test uses fixed frames by default. On a disposable
Fleet worker with Node 24, Bun, Chromium and the pinned Rust toolchain,
run from `pkgs/id` to exercise three independent browser contexts through
the real editor, signed membership, opaque database reopen, role change,
removal, key rotation and grant-holder read. It opens no listener.

```sh
(cd ../id-explorer && npm install --no-audit --no-fund && node node_modules/playwright-core/cli.js install --with-deps chromium)
(cd web && bun install --frozen-lockfile)
ID_GRAPH_GROUP_BROWSER=1 cargo test --locked -p id-web --lib test_signed_membership_and_cold_replica_gate_live_group_delivery -- --nocapture
```

### 4. Session close

#32506 owns the session schema. #32507 supplies the host and opening
head, #32508 closes it once, and #32511 verifies it. Persist one immutable
close record per `(doc, session)`. Timestamps are Unix milliseconds.
Require close time at or after open and unique authenticated participants.
Use the descriptor's classification. Session existence is unlisted.
Unauthorized observers may see existence only. Do not persist tags 4 or 6,
cursor positions, idle times or names supplied by cursor frames.

Commit the scoped session record as a content reference in one
[`ChangeKind::Session` changelog entry](crates/id-store/src/talk_page.rs).
For the `EntryRef::Content` commitment, hash the session record's compact
UTF-8 JSON in the order of its required fields in the schema. Sort the
participant keys by byte value and encode range fields as `first, last,
count`. Use the same BLAKE3 profile as the changelog. The host signs the
entry against the document descriptor digest. Check
the host against session admission evidence independently of any directory
hint. Append via `EntryDraft::genesis` or `after`, and require
`verify_chain` and the expected head before accepting it. Preserve signed
commitments under redaction. A retry must reuse the original close record.

For N accepted batches, the `OpLogRange` uses raw 32-byte first and last
operation IDs in session order and count N. For N=1 they coincide.
The final signed predecessor chain must cover N distinct operations and
end at that first ID in reverse traversal. Verify every operation against
the session and doc. For zero edits use a null range and omit
`EntryRef::OpLog`, since Rust refuses a zero-count range. No step bodies
belong in the changelog. The current `end_note_session` covers checkpoints
and skips empty sessions. Graph sessions must count batches and preserve
an empty close instead.

### Verification targets

[Interchange vectors](web/src/test-fixtures/collab-graph-v1.json) reuse the
editor corpus. Each case starts on its own initial head. The `baseCase`
index selects the starting document in
[the corpus](web/src/test-fixtures/prosemirror-step-corpus.json).
Each `stepIndices` pair selects a case and a step, both zero-based.
`frameHex` is MessagePack for tag 1, version 0, those steps and client 7.
Different legal map encodings may have different source bytes. Use the
provided frame verbatim for length and payload comparisons. The expected
`pmJson` is the decoded string's UTF-8 bytes, excluding the fixture's
surrounding quotes. These are unsigned decoder and fold fixtures.

From `pkgs/id/web` on Fleet or repository CI, run the following checks.
The first uses an isolated Python environment with `jsonschema` 4.25.1 to
validate decoded records against Draft 2020-12. The editor tests use the
locked MessagePack decoder and both ProseMirror schemas. They compare the
recovered document with the corpus and the exact saved bytes.

```sh
uv run src/test-fixtures/test_collab_graph_schema.py
bun install --frozen-lockfile
bun run test src/collab-graph.test.ts src/prosemirror-step-corpus.test.ts src/collab-step-budget.test.ts
```

A full integration run must additionally verify these outcomes.

| Path                               | Required observation                                                                                                                                                                                                                |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Web create and CLI lookup          | `id cat` by descriptor and by bound name returns the same authorized checkpoint. A rebind preserves the old pin.                                                                                                                    |
| Two steps in one batch             | One author operation, one session position, PM version +2. The cold fold matches the saved PM bytes and hash.                                                                                                                       |
| Valid prefix then invalid position | Rejection at index 1 leaves the prior PM bytes, version, op log and changelog intact.                                                                                                                                               |
| Concurrent writers                 | Catch-up follows the host sequence. Reordering, a bad signer or altered body fails at the affected batch. Preserve competing heads through range sync.                                                                              |
| Session close and retry            | Exactly one host-signed entry, correct batch range or null, and no cursor graph objects.                                                                                                                                            |
| Replay labels                      | Live is captured-only. Complete verified closed history is class 1. Name the missing range for class 2 when state survives elsewhere. Lost state is class 3. Withheld evidence and invalid signatures are separate from lost state. |

### Fleet proof for the private host

For a fresh sparse checkout, run the following in the Fleet runner from
the repository root on the pushed SHA. Include the pinned Rust toolchain
and Bun in the runner environment. Cargo reads files under `contract` and
`nix` during compilation. TypeScript also imports `browser/src`. For an
Explorer payment regression run on this runner, install Explorer's Node
dependencies before running the Worker suites. The fuzzer itself needs
no npm install.

```sh
set -eu
git sparse-checkout add pkgs/id pkgs/id-explorer
cd pkgs/id
out=$(mktemp -d)
export ID_GRAPH_COLLECTION="$out/collection"
mkdir "$ID_GRAPH_COLLECTION"
export ID_PM_FOLD_CLI="$PWD/web/src/test-fixtures/fold-graph-editor.ts"
(
  cd web
  bun install --frozen-lockfile
  bun run typecheck
  bun run test src/collab-graph-live.test.ts src/collab-graph-editor.test.ts src/collab-graph.test.ts src/collab.test.ts src/editor.test.ts src/collab-step-budget.test.ts src/prosemirror-step-corpus.test.ts
  ID_GRAPH_EDITOR_WRITE="$out/seed.json" bun run test src/collab-graph-native.test.ts
)
nix develop . --command cargo test --locked -p id-store --lib collab_graph
nix develop . --command cargo test --locked -p id-store --test collab_graph --test collab_witness
ID_GRAPH_EDITOR_WRITE="$out/seed.json" ID_GRAPH_EDITOR_READ="$out/receipts.json" \
  nix develop . --command cargo test --locked -p id-web --lib collab::graph -- --include-ignored
(cd web && ID_GRAPH_EDITOR_READ="$out/receipts.json" bun run test src/collab-graph-native.test.ts)
nix develop . --command cargo test --locked -p id-cli --lib test_cli_parse_cat
nix develop . --command cargo test --locked -p id --no-default-features --lib graph::document::tests
ID_GRAPH_EDITOR_READ="$out/receipts.json" \
  nix develop . --command cargo test --locked -p id --no-default-features --test collab_graph_cat -- --include-ignored
```

Each invocation of the editor exchange runs one direction. Require both
directions and the native test in the same checkout. The input and receipt
files and private collection must be new. The CLI reads the same closed
collection by graph ID, signed name and revision pin. Its stdout must
match the editor bytes exactly. A mismatched owner must get no bytes. The explicit native tests use a pinned editor fixture
and synthetic signing identities. They neither publish a collection nor
enable an HTTP endpoint.

### Fleet proof for live sessions

Use the same revision for both native examples and the browser client.
Run these commands from `pkgs/id` on Fleet with Node 24, Bun, the repository
Rust toolchain and Chromium's system libraries. The checkout above includes
`apps/tic-tac-toe/program/tic-tac-toe.wasm`, which the CLI embeds even when
only the web examples are built. A narrower checkout must also include that
directory, the web scripts, editor fixtures and Explorer's graph modules.

```sh
set -eu
test -s apps/tic-tac-toe/program/tic-tac-toe.wasm
(cd web && bun install --frozen-lockfile && bun run typecheck)
(
  cd ../id-explorer
  npm install --no-save --no-package-lock --include=dev ws@8
  node node_modules/playwright-core/cli.js install chromium --only-shell
)
nix develop . --command cargo build --locked -p id-web --example collab_graph_peer --example collab_graph_authority
bin="${CARGO_TARGET_DIR:-$PWD/target}/debug/examples"
export ID_GRAPH_BROWSER_BRIDGE="$bin/collab_graph_peer"
export ID_GRAPH_AUTHORITY="$bin/collab_graph_authority"
export ID_GRAPH_EDITOR="$PWD/web/src/test-fixtures/fold-graph-editor.ts"
test -x "$ID_GRAPH_BROWSER_BRIDGE" && test -x "$ID_GRAPH_AUTHORITY" || exit 1
node web/scripts/collab-graph-browser.mjs
```

The driver uses Explorer's esbuild and playwright-core, plus the explicit
WebSocket dependency above. Require both WebSocket and iroh results with
`nativeRestart: true`. Each must show six accepted operations, replay of
position 5 for the lost acknowledgement and positions 2 and 3 for the
offline editor. The driver rejects changed bytes and author mismatches and
compares the reopened database to the final editor state. A run without the
peer helper covers WebSocket only. A run without the authority helper uses
an in-memory replica. These are private loopback checks with fixture keys.

### Private graph editor admission (#32507)

The trusted shell hands the ID app an existing snapshot, its opening
record, a revocable local replica and a function that mints a fresh
connection for each join. A graph document cannot select a transport.
The replica authenticates the signed directory hint and returns a target
plus a pair of single-use endpoints. Control carries the range cursor,
signed evidence and reservations. Only the existing binary step protocol
and heartbeat use the data socket. Losing either closes the pair.

Keep the editor private until admission and catch-up succeed. A dropped
connection preserves the same editor and unconfirmed edits for explicit
rejoin. Revoking the launch destroys the view. Never route the private
contents through ordinary file saves, tag lookup or draft recovery.

For the private app acceptance run the same web build, Chromium install
and native authority build as above. With the authority and editor paths
set, run `node web/scripts/collab-graph-app.mjs` from `pkgs/id`. This
requires the native authority in socket mode. The test loads the built
application in two Chromium processes and types into both editors. Both
WS and iroh must reject stale admission, replay positions 2 and 3 and a
lost acknowledgement at 5, resolve concurrent edits signed against the same version, then match both replica logs and the reopened
host through version 8. Withdrawing the grant must remove each view.

### Hosted session binding check (#34301)

The hosted variant uses the front-door entry point and compatibility date
from `hosted-worker/wrangler.deploy.toml` inside a private workerd runtime.
It migrates a temporary D1 registry, provisions two ephemeral callers and
routes each upgrade through a service binding to a separate Worker. One
session actor owns the `GraphSessionReceiver` and grants from its live
authority. Only the harness has the actor stub for issuing or withdrawing
grants. Both trusted Node replicas use the hosted connector against a
private TLS gateway with a temporary certificate. The gateway passes
the two native headers to the front door. Each browser receives only
single-use loopback paths and the public target from its replica.

Use the Fleet checkout, Chromium, native authority and editor environment
above. From `pkgs/id`, run

```sh
(cd hosted-worker && npm install --no-package-lock --include=dev)
node --test hosted-worker/smoke/graph-binding.test.mjs
(cd web && bun run build)
ID_GRAPH_HOSTED=1 ID_GRAPH_PRESENCE=1 node web/scripts/collab-graph-app.mjs
```

The standalone test checks the unconfigured refusal, authority identity,
fresh D1 decisions between upgrades, replay, stale membership and withdrawal.
It echoes messages inside the actor. The browser run connects the actor to
the native Rust authority and requires ten successful upgrades across five
join attempts. Revoking one member closes that editor’s live connection.
The other stays online until the host restarts. The iroh run remains
independent of the Worker.

These are private checks only. They neither provision a live caller
directory nor activate a production graph session service.

## Host ABI & Platform Contract

Alongside collaborative document step validation in `id-web` and `id-store`, Roc guest worlds and browser apps execute against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](examples/roc-world/ABI.md), [`host.zig`](examples/roc-world/host/src/host.zig), and [`sandbox.rs`](crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](examples/roc-web-wasm/ABI.md) and [`host.zig`](examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](examples/roc-world/ABI.md#capability-protocol).

## Scheduled Verification & Exchange Cross-References

- **Workspace CI workflow:** [`.github/workflows/id-check.yml`](../../.github/workflows/id-check.yml) runs on a daily `41 8 * * *` (`08:41 UTC`) schedule and `workflow_dispatch` (`5–60 min` per-job timeouts covering `pkgs/id` workspace verification).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
- **Patch-series exchange contract:** Living specification updates follow the flat `r3` exchange layout in [`doc/living/patch-series-exchange.md`](../../doc/living/patch-series-exchange.md).
