# Explicit handoff destination jurisdiction (#3898)

Lane oc-code-07, task 13810. Atlas public-surface query
`01a2491b-454e-76d6-92b2-4e4ec31f497f` disclosed no hits (198 withheld).
Live issue/main and the existing coordinator contract govern this slice.

## Contract

Carry an optional explicit destination jurisdiction through handoff start,
coordinator journal, active state, and export/import receipt correlation.
A bound coordinator requires exact equality with its stored world jurisdiction
before appending a start. The legacy start API supplies no jurisdiction and
therefore refuses on a bound coordinator. The operations gate remains first.
Region strings never confer jurisdiction authority.

Checked recovery validates every start against the supplied catalog binding;
legacy jurisdiction-free journals remain readable by unbound recovery, but
cannot silently become partition-assured through checked recovery. Journal
serde defaults preserve legacy decoding; receipt fields are explicit Rust API
inputs, not populated from region labels. Replayed starts with explicit labels
must agree with a checked recovery binding.

The caller must obtain the destination label from its authoritative catalog.
Label equality is not authentication of a target region, journal, owner map,
world identity, or receipt producer. This slice does not wire a shard actor or
production handoff transport; those must supply the explicit catalog authority.
Guests remain disabled. Full #3898 is not completed.

## Verified when

A targeted equality-matrix property test establishes: absent/foreign destination
on a bound coordinator refuses without mutation; matching explicit destination
persists in the journal and active state and survives checked replay; receipts
with absent/foreign labels cannot advance that handoff. Example acceptance
checks cover the disabled gate and legacy serde/recovery. The oracle is exact
optional-label equality plus complete pre/post coordinator-state equality on
refusal. Run tests remotely, first with behavior still unchanged to capture the
regression, then with implementation. Record actual terminal outcomes separately.
