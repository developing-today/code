# #3899 Phase 4 slice: verified new-ID migration candidate

Date: 2026-12-14
Issue: [#3899](https://github.com/developing-today/code/issues/3899)
Lane: `oc-code-05`
Design: [#3397, Phase 4](../2026-11-01_design_id3397.md)

## Intent

Implement the first independently reviewable Phase 4 step: accept an ordinary source-signed world export, verify it against the pinned source key, and stage a copy under a caller-chosen **new world ID**. The source remains authoritative. The candidate is stored under a reserved nested migration-staging directory, not in the target host's world registry, and cannot be started through normal host discovery.

The repository already has signed export verification (`world_export::import_world_from_file`) and a durable new-ID journal fork (`world_store::fork_world`). The new module interface composes those primitives while keeping target registration outside the operation.

## Interface and invariants

`HostLifecycle::prepare_migration_candidate(export_path, pinned_source, target_id)` will return a typed candidate receipt and its staging path. Its externally observable contract is:

- The source export must fully verify under `pinned_source`; a wrong key, incomplete export, or invalid signature leaves no candidate.
- `target_id` must be a valid, different, unused world ID. The staged journal's `Created` header names `target_id` and its `Forked` provenance names the source ID.
- The source journal, source lifecycle record, and target host file are unchanged. The target is **not adopted, registered, or serving**.
- Membership policy remains explicitly pending. The signed source history is not authority to serve the candidate; a later slice must reissue memberships under target policy before adopting it.
- Repeating the same verified export (same source ID/key/journal digest and entry count) with the same target ID returns the same prepared candidate. A conflicting source or target collision fails closed rather than overwriting it.

This candidate is staged beneath `.migration-staging/`, which is not a direct journal-bearing world directory and is ignored by host-file rebuild. Target-policy membership reissue, discovery switch, source tombstone, and reference-safe cleanup remain later Phase 4 steps.

## Failing-first oracle

The focused `id-worlds` test will create a live source with a signed export, prepare a target candidate, and assert: the source is still live with byte-identical journal; the candidate has a distinct ID and source-fork provenance; the target host file does not list the candidate; and repeating the same request is idempotent. A wrong source key and an occupied/tombstoned target ID must refuse without creating a candidate.

Verification will run remotely through Fleet. Success establishes only this staging slice, not completion of #3899's full migration acceptance.

## Decision provenance

Live revalidation on 2026-12-14 found #3399, #3898, and #3401 closed and PR #24857 merged at `b5803d69c23e0b1dbfa358774e900bcfe1076b29`. The two carried verification handles remain queued and reference the deleted branch for that already-merged tombstone/partition slice; they do not validate this new-ID staging slice. Atlas public/shareable search query `01a273fa-54e2-79b6-9072-d915bdc06f11` returned no hits.
