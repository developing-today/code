# Safe history compensation

POST `/api/stores/:id/history` accepts `{expectedVersion,commandId,action:'undo'|'redo',targetEventId}`. The caller cannot provide before/after snapshots. The server retrieves the original event within this store and the last compensation for that original. Generic edits (`change`) and dedicated `variants` operations are eligible; steering, policy, and compensation events are not. Redo requires an earlier uncompensated undo. The same command ID retries idempotently.

Compensation traverses changed object fields and ID-keyed collections. Unrelated later field/entity edits survive. Every changed field must still equal the expected original endpoint, otherwise the operation returns 409 without mutation. Deleting a group created by the target event requires that group be unchanged; graph validation prevents leaving newer descendants orphaned. IDs and original record authors are restored from authoritative event data. Reorders require the same relative source order; unrelated inserted records are retained. Non-ID arrays are atomic fields.

The existing store CAS and atomic event+snapshot transaction persist a new `history.undo` or `history.redo` event, target referencing the original ID. Policy and steering state cannot be changed by compensation. Scoped stores remain read-only for history. No original event is deleted.

UI must submit this route and refetch. Build undo/redo buttons from eligible original change/variants events and subsequent history.undo/history.redo targeting them. Do not call generic /events with client-supplied undo snapshots; that route now rejects reserved operations. Reapply/merge remains a separately reviewed ordinary edit, not a historical undo.

## Bounded historical snapshot validation

Before recursive equality, cloning or compensation, an iterative preflight validates the current snapshot and both authoritative historical endpoints independently. Each must be a JSON object tree: plain/null-prototype objects, dense arrays, strings, finite numbers, booleans and null. Cycles, accessors, non-enumerable/symbol properties, sparse/custom-property arrays and non-JSON values are rejected without invoking getters. Shared acyclic subtrees are allowed and counted once per occurrence, as in JSON serialization.

Each snapshot has a maximum depth of **64** (root depth 0), **100,000 value nodes** (root included), and **4,194,304 UTF-16 code units** across object keys and string values. Array indices are structural, not text keys. Limits bound existing recursive work without changing event storage or requiring a schema tag/migration. They are traversal budgets, not a streaming JSON-parser or ingress-size limit. Existing snapshots within the budgets retain their inverse/redo semantics; unusually large legacy snapshots remain stored but cannot be compensated through this route.

Malformed or over-budget snapshots return **409** with `Invalid historical snapshot` before any store/event write. No partial compensation, receipt, revision or timestamp change is allowed. This is a bounded BA-W03 slice, not event upcasting, retention, or full workstream completion.

Tests: keyed-object inverse, unrelated edits, touched-field conflict, order and ID preservation, group create compensation, lifecycle rejection, protected-state rejection, API actor/store bounds and 1,000 inverse/redo noninterference cases. Exact depth/node/text boundaries and malformed-value cases use an independent budget oracle; 200 seeded generated JSON trees verify legacy inverse/redo noninterference. API tests inject malformed authoritative historical endpoints and compare complete store/event rows before and after rejection, then restore a valid legacy event to verify compensation and idempotent retry.
