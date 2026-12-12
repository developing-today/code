# Stored owner versions — IDEA-0005 slice (#22049)

oc-code-08, 2026-12-11. Ingest already retains signed writer-set bodies; the pure
projection already separates stored claims from counted claims. The missing seam is
constructing `OwnerVersion` from retained events rather than caller-supplied bodies.

Add `EventStore::stored_owner_version(id, resolution)`: applied writer/rescind events
with retained, commitment-checked bodies become projection versions. Owner, sequence,
and publishing frontier come from the signed header. Missing bodies, unapplied events,
and unrelated kinds return `None`; corrupt retained objects remain errors. Direct group
entries use the existing resolved-state snapshot helper, with its documented limitation:
this is not frontier-historical group resolution and does not make that claim.

Verified when: remotely running `cargo test -p id-events --lib event_store::writer_set`
shows the persisted stranger claim is uncounted before admission, remains uncounted for
prospective admission, and counts after explicit include-history admission without
re-ingest. Generated writer identities and history flags use that invariant as oracle.
Additional boundary tests cover rescind metadata and absent/non-writer objects.

The broad issue remains open: subject-oriented capped claim discovery and historical
membership resolution are not delivered here. Inventory stays partially landed.

Atlas provenance: query `IDEA-0005 accept all ingest writer set views`, query_id
`01a265c7-3edd-7237-b45d-f3ce80cb1bd2`, context `public-surface`, effective ceiling
`shareable`; no shareable hits. Scope follows live source and the linked investigation.

References: [trust model](../2026-10-30T19-11-04Z_investigation_trust_visibility_model/2026-10-30T19-11-04Z_investigation_trust_visibility_model.md),
[issue #22049](https://github.com/developing-today/code/issues/22049).
