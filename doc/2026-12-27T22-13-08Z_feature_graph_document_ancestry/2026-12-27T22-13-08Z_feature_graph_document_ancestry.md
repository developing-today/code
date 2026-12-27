# Verified document ancestry for merge review (#32509)

## Request

Use the closest common signed checkpoint as the editor's starting point.
Recover each branch's original signed operations even after a restart.
An older common pin can repeat an edit and change the apparent conflicts.

## Decisions

Read the union of the two pinned histories at one redb transaction.
Verify every revision against the namespace owner's key and the descriptor
under the viewer's classification ceiling. Fold the signed parent edges
through the note checkpoint engine. Among the common revisions, discard
any revision that is a parent of another common revision. Require exactly
one remaining revision and two distinct, incomparable pins.

Follow each session from its pinned opening or its parent checkpoint's
inclusive frontier. Check operation signatures, positions, previous
operations, author backlinks and historical grants. Return only the exact
post-base frames on each branch. Refuse a repeated operation, a missing
step history or a nested join after the base. A nested join requires its
own recorded transform before it can serve as a replayable edge.
Bound the union traversal separately from the two editor path budgets.

The host must pin the editor build, authorize the viewer and replay the
frames against the returned base bytes. This read cannot issue a merge.

## Verified when

An offline fork survives a cold reopen with ambiguous latest state.
The nearest checkpoint is selected even across a session restart.
The projected frames and version offsets equal exactly the accepted
suffix on each side. A wrong owner, stale grant, substituted operation,
ancestor pair, missing history or two incomparable common ancestors
refuse the projection.

---

## 2026-12-27T22-24-42Z Update: admitting the reviewed result

Bind the catalog receipt ID, ordered graph objects, nearest signed
checkpoint, explicit choices, transform proof and output target inside
the signed note revision. Keep the previous encoding for ordinary
checkpoints. A witnessed merge cannot enter through the ordinary save
or attestation paths.

Acquire the document writer before checking the current pair of heads.
While holding that writer, obtain the two authenticated paths and ask
the trusted editor to retrieve the signed receipt and reproduce the PM
state from the receipt ID. Compare the result and every decision field.
Roll back all rows if the parent set, permission, proof or fold changes.
On retry accept only the same admitted result as the sole current head.
Historical replay verifies exact pins without requiring a current head.

**Verified when** a resolved overlap survives a restart, binds both note
parents and independently verifies against the catalog's signed decision.
A new fork, a forged decision, a stale parent, a different editor result
or a revoked grant leaves the old heads and their proofs intact.

---

## 2026-12-27T22-44-01Z Update: signed merge audit trail

The signed note parents and catalog receipt prove the merge operation.
The document's talk-page chain must also record its place among sessions.
Append one owner-signed `Merge` entry inside the admission transaction.
Reference the new revision, both parents in review order, common base,
catalog record, proof and resulting graph object by content ID. Check the
retained changelog head under the writer lock and verify the note and
origin signatures whenever a reader encounters a merge entry.

Use the existing selection journal and ranking policy for document
revisions. A private edit can be pinned. Only nominated public children
can win a ranked follow. Changing the winner leaves exact pins intact.

**Verified when** a session, reviewed merge and later session verify as
one signed chain after restart. Retries leave exactly one merge entry,
a stale head or wrong signer rolls back the note and dangling entries
block replay. The typed ranking fixture chooses two successive public
document winners while retaining the original pin.
