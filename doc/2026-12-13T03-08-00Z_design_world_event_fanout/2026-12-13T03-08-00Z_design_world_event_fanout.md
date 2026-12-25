# Shared live world delivery

A large room currently copies every event into each listener, copies it again
through the actor for projection, serializes it per session, then constructs
a semantic change even for clients that never requested the agent profile.
The payload can be much larger than its sequence and principal.

## Delivery boundaries

Keep the existing owned subscription for callers that need it. Give the
session driver a second bounded broadcast of shared committed events. Both
paths preserve order, lag reporting, closure, and the snapshot recovery path.
Allocate each ring only on its first subscription. Only clone an event
across channels when both have subscribers.

Every live delivery still asks the actor for this viewer's current join
authority and effective scopes. That command needs only the credential.
Apply the same projection as snapshots, catch-up and the existing public
projection API. Withheld events advance the cursor. A redacted projection
owns an independent payload and an independent encoding. Never share
authorization decisions, credentials, snapshots, views or semantic changes.

Serialize a visible live event lazily. A common frame can retain up to 16 KiB
in its shared envelope. At 256 entries, the live broadcast holds at most
4 MiB of additional encoded text, plus any in-flight sends already outside
the ring. Larger valid frames take the ordinary owned path. All deliveries
still charge the session and world byte meters, honor the send deadline
and run transport-specific backpressure. The default transport adapter
copies into the existing text send. Iroh can write a borrowed string.
Cancelling a pending write releases both queue tickets as refused sends.
Semantic changes allocate JSON only for a matching agent subscription.

## Verification

Compare live frames with direct serialization of the projected event, check
withheld and revoked readers after a warm cache, lagged readers, failure
accounting and oversized frames. Exercise concurrent readers of one world
and count distinct shared encodings. Use real session and transport tests
for behavior beyond the in-memory fanout measurement. Keep timing observations
separate from production capacity estimates.
