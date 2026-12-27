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
