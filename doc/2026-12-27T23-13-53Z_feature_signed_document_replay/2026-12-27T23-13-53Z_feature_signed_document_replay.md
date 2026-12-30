# Signed document replay (#32511)

## Request

Rebuild a closed editing session at a separate reader using only the
recorded objects and independently authenticated policy. Show the
difference between an exact fold, a bounded approximation and lost
state. Live sessions remain captured-only.

## Decisions

Use the existing descriptor, snapshot, signed session record, operation
headers and talk-page chain. Verify the chain to the caller's retained
head. Match the signed session receipt to its host and exact operation
span. Verify the actor, authority, order, payload hash and ProseMirror
fold at each position. Pin the editor and opening snapshot through the
trusted host. The serving node's identity comes from its authenticated
transport. Neither the source of the bytes nor the editor client ID
confers author rights.

A missing body retains its signed header. Only independent evidence that
the body survives elsewhere permits a Class 2 reconstruction. Stop at
the last verified state before a gap, and keep checking subsequent
headers, authority and supplied bodies. Label confirmed irrecoverable
loss as Class 3 and return no document. Unknown availability, missing
authority, an invalid signature or a missing header cannot establish any
of those classes. Tombstoning removes only the text allowed by the
talk-page rules. A signed commitment cannot be rewritten.

## Verified when

The recorded example reproduces the expected canonical bytes in an
independent reader. Byte flips, a different author, wrong sequence and
missing historical authority fail at the offending position. Removed
body ranges name both host and author positions. Class 2 stops before
the gap, Class 3 discloses no partial document, and a live editor
never claims a closed replay.
