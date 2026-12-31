
## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.
