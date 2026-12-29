# Group document access history (#32510)

## Request

Keep grants, revocations and membership changes in the document's
signed changelog. A reader rebuilding access must be able to identify
the exact authority used at each batch, even after a later revocation.

## Decisions

Reuse the document's signed talk-page chain. A Mark entry references one
typed access record containing the document ID, classification, actor
and canonical group event or grant envelope. The signer must match the
actor. The current access authority is the content ID of the last signed
access entry, including its position and predecessor. A new write checks
the retained head and replays the complete proposed access history under
the same writer lock.

A private group can register an access-only descriptor before any
encrypted editor state exists. This registration never admits a plain PM
snapshot. The host checks clearance and access before exposing records.
The store checks signatures, canonical bytes and document identity.
The web group authority additionally compares every membership record
to an independent, verified group feed and folds each settled update.
Replay uses original admission times. Live access still checks current
time, membership, revocations and the independently pinned authority.

## Verified when

Real signed group changes, a scoped grant and its revocation reconstruct
the same permissions and authority after a cold reopen. A downgrade takes
effect immediately, a stale feed cannot omit a removal, and a forged
actor, stale chain anchor or invalid delegation leaves the prior chain
unchanged. A reader below the classification ceiling learns no history.
