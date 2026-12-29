# Historical audit of encrypted groups (#32511)

## Request

Keep a removed member's earlier encrypted operations attributable.
A node without the decryption key must be able to verify the writer's
role and position against recorded policy, while making no claim about
reconstruction of the private text.

## Decisions

Start with an independently pinned opening, session and author positions,
admission time and access ID. Compare the entire signed access history
against the authenticated group log. Rebuild the prefix that was current
at admission, then evaluate its encryption policy, role and historical
clearance against the exact ciphertext and signed header. Never hand
this historical projection back as a live delivery capability. Use the
same signed-header decoder as the document store.

## Verified when

A separate, keyless audit after cold reopen verifies an encrypted
operation from a member who has since been removed. A stale access
reference, altered role history, incorrect time, missing clearance,
modified ciphertext or incorrect position all fail. A later operation
from a different author still proves both ordered commitments. The audit
returns signed metadata only and never a Class 1 content assertion.

The same retained head verifies closed sessions on both sides of a
recorded transform merge. Removing that middle entry must invalidate
both recordings. A dropped review summary retains its signed hash and
requires a later signed tombstone.
