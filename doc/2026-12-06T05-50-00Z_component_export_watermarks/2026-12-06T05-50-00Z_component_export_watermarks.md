# Authenticated two-source export targets

Refs #15538. The hosted producer emits an event-source watermark and a UserDO
state watermark; the Rust manifest currently discards both. This slice carries
and signs those targets at the existing export/import boundary.

`ExportWatermarks` matches `hosted-worker/src/export.ts`. Its event watermark is
**the full snapshot's applied-event count**, not a sequence number, D1 bookmark,
per-chain frontier, or delta offset. Counts span all authors. Delta exports need
a separate versioned contract; these marks must not be reused for them.

The optional manifest field preserves old exports' canonical signed bytes when
absent. When present, a domain-tagged canonical extension authenticates residency,
event count, and state target. Removing, adding or changing any mark invalidates
the signature. Verification also checks the full-snapshot event count against
the received object set. The opaque import token retains the authenticated marks.

The normal event/blob importer cannot restore UserDO KV/meta state: no state
payload or replay sink exists in that path. It must report the signed state
target as pending and must not claim whole-export completeness, even when all
event/blob entries were accepted. Zero is still a pending state snapshot, not
proof that an empty UserDO was restored. No caller-supplied completion override
is added. Legacy event/blob-only exports retain their existing behavior.

Verified when: signature-tamper tests cover both marks and residency; wire
roundtrips retain authenticated marks; signed inconsistent event counts refuse;
and the real ingest path reports pending state after successful event/blob replay.
Full #15538 acceptance still needs KV/meta export/replay and producer-to-binding
service plumbing; no production deployment or migration is part of this change.
