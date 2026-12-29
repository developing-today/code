# Local namespace signals

`new NamespaceSignals(authority, trust)` reads the account catalog. It
does not install tables, enroll users, sign receipts, change ownership
or publish names. Both methods take one stable namespace ID and the
authenticated reader supplied by the host. The ranker receives immutable
data. Its output cannot authorize a write or establish object eligibility.

## Host boundary

The synchronous host supplies the pinned Unicode `normalize` adapter,
`ceiling(reader)`, `operator(reader)`, `eligible(namespace, reader)` and
`exists(target, classification)`. Eligibility includes discoverability,
the reader's access and the policy for unlisted roots. Routine reads
and lookalike counts require an explicit true result for each root.
The target check must verify the actual object and its visibility.
Use the lifecycle service's `lastActive`, `groupExists` and
`dormancyPolicy` when checking its operator-only list.

The reader checks the home, immutable genesis, claim and actor
signatures, server receipts, grant ancestry and ownership boundaries.
The era ID commits to the preceding era and the exact command causing
the move. A merge and its appeal are joined through the membership
index even for named roots whose commands live on the primary.
The catalog is read again after signature verification. A change to
the snapshot or reader authorization suppresses the result. Broken
evidence rejects the read. A missing, hidden or ineligible root returns
null. These operations add no public endpoint.

## Ranking

`await signals.read(namespace, reader)` returns a snapshot as of
`asOf` in milliseconds. The earliest eligible publication sets
`firstPublished` and `ageMs`. Both are null until publication. The
top-level `editTimes`, `edits`, `latestEdit` and `activity` belong to
the current ownership era. The ordered `eras` array gives each era's
ID, start, end, transition reason, edits and activity. An open era's
end is null. Canonical configuration has no registration timestamp.
Its permanent era starts at an unknown time. Verification resets at
an ownership change. Explicit claim revocation and lapse are distinct.
Detection alone cannot lapse a namespace.

`reverts` counts returns to an earlier visible target in the current
ownership era. Each path and version rank has its own history in catalog
order. Versions `1` and `1.0` share a rank. Publishing A, B, A, A counts
once. A withheld target breaks that sequence for its path and rank.
Only the total leaves the projection. Mirrors lack local publication
history and report null. A scoped host observation of `reverts` takes
precedence, including an explicit null to withhold the metric.

An activity source ID without a verifiable timestamp cannot establish
an era. Optional `activity(source, namespace)` supplies a trusted record
with `source`, `namespace`, `classification`, `era` and `timestamp`.
The record must match its scope and fall within that era. A signed
publication already counted by ID is never counted again as activity.

The snapshot includes the current freeze level, approved annotations,
claim class, canonical status and a count of other eligible roots with
the same spelling or a different spelling and the same Unicode skeleton.
Primary account spellings and skeletons are omitted. No peer names,
grant references, reporter identities, dispute evidence or target IDs
are returned. Emergency full freezes withhold routine facts. Dormancy is
null outside the authorized operator view. The host must retain that
reader boundary when publishing explanations.

## Audit

`await signals.provenance(namespace, reader, { after, limit })` requires
an enrolled operator with at least internal visibility and sufficient
ceiling for the namespace. It returns up to 100 items in receipt-time
order and a `next` offset for the same snapshot. Start at zero and
restart pagination after a catalog change. Every item retains its
immutable signed record ID, actor, home, authority, operation, era and
server timestamp. Effects identify freezes, decisions, transitions
and canonical repointings. Related commands retain their original IDs.
Withdrawn content has a withheld status and no target. The audit omits
raw control payloads and private dispute evidence.
