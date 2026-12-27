# Merging divergent graph document edits (#32509)

## Request

Show the author where two offline branches conflict. Preserve edits to
different regions when the author selects one side of a conflict. The
resulting revision must be reproducible from its two signed parents.

## Decisions

The private host verifies the descriptor, pinned editor, signed revision
ancestry, snapshot bytes and signed batches before exposing a projection
to the editor. The editor's proposal carries no authority to write.
It takes one common base and two ordered, divergent paths of steps.
A bounded fold uses the existing MessagePack decoder and ProseMirror
schema and checks the expected tip of each branch before comparison.

Report conflicts in base document coordinates, with source operations
and step offsets for each side. Treat steps that edit previously inserted
content as dependent. Group related edits for the author's decision so
choosing one side cannot accidentally leave a partial edit. A decision
names the base and both ordered heads. Reject stale and surplus decisions.
Use ProseMirror mirror mappings to preserve positions inside earlier
insertions. A failed mapping or invalid result withholds the entire
proposal and identifies the step for manual repair.

The proposal is an input to fork review (#32464). Signed ancestry,
durable recording of the resolved fold and sync evidence need independent
verification in the store and the review tool before #32509 can close.

## Verified when

A fold from a known snapshot preserves two disjoint edits including
positions after a UTF-16 length change and edits inside earlier inserts.
An overlap produces base ranges and no output until explicitly resolved.
Either choice preserves unrelated edits and replays to the expected
document. Mismatched inputs, reused operations, wrong frame versions,
stale choices and over-budget paths fail without producing a proposal.
