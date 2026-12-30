# Exchanging conflicting offline document revisions (#32509)

## Request

Two disconnected copies of one private document may sign different
edits at the same author position. Exchanging their evidence must
preserve both revisions and tell each caller a merge is required.

## Decisions

LogSync compares author heights. Equal heights cannot establish equal
heads. It cannot transport a rival header at an occupied position. The
document host exchanges an explicit, bounded proof for each selected
checkpoint over an already authorized private channel. No new network
listener is needed.

Each proof carries one complete session rooted in an existing signed
parent, the original signed operations, the exact PM projection and the
signed note revision. Validate the parent, namespace signer, editor
build, complete predecessor chain, authority evidence, body and fold.
Refuse a partial session, an unanchored author, a changed operation or
a missing grant. Keep imported evidence separate from live cursors and
the local author's append positions. The ordinary live equivocation
guard still applies.

Commit the proof, note and forked head atomically. Return all resulting
heads and each conflicting author position. Exact reads can inspect
either branch. A latest read stays ambiguous until explicit admission
of the reviewed two-parent merge.

## Verified when

Two independently opened redb stores start from the same signed note,
then accept distinct first operations for the same author. A two-way
exchange reports the collision and both heads on each peer. Restart,
duplicate exchange and subsequent reviewed merge preserve the original
evidence. A rejected proof leaves all live and historical state intact.
The separate LogSync regression confirms the limit that necessitates
this exchange.
