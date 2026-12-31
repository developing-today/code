
## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.

## Round 33 fix-forward lane B — set fix12b33-id-store-2 (PR #35992)

Verify-1 run 53022743984: `TEST_RC_id-store_audit_graph_index_20261231_165109_proptest=101`,
`CLIPPY_RC_id-store=101` (clippy errors only on baseline `id-core/*` / `id-grants/*`
paths; no own test path reached).

Root cause (3 compile errors, all in
`pkgs/id/crates/id-store/tests/audit_graph_index_20261231_165109_proptest.rs`):
`prop_assert!` stringifies its condition into a format string, so the struct-pattern
braces in `prop_assert!(matches!(res, Err(IndexError::Corrupt { table: "willow_3d", .. })))`
fail with "invalid format string: expected `}`, found `t`/`f`" (lines 133, 427, 505).
Fix is test-side only: bind each `matches!` result to a named bool first, then
`prop_assert!(bool)`. Assertions unchanged in strength.

Oracle alignment (production citations):
- Short willow value → `Corrupt { table: "willow_3d", .. }`:
  `pkgs/id/crates/id-store/src/graph_index/codec.rs:320-324` (`decode_willow_3d`
  rejects non-72-byte values via `corrupt("willow_3d", ...)`); variant shape at
  `pkgs/id/crates/id-store/src/graph_index/types.rs:469-474`.
- Oversized `type_tag` → `ValueTooLarge { field: "type_tag", .. }`:
  `types.rs:565-572` (`validate_type_time`), invoked by `append_type_time` at
  `pkgs/id/crates/id-store/src/graph_index/secondary.rs:124-130`.
- Oversized willow path → `ValueTooLarge { field: "willow_path", .. }`:
  `types.rs:590-597` (`validate_willow`), invoked by `append_willow_3d` at
  `secondary.rs:158-164`.
- Author-seq window is `[lo, hi)`: `secondary.rs:1080-1096` (Included lower /
  Excluded upper bound), matching the test's `t >= lo && t < hi` oracle.

Clippy hardening (own path, since clippy never reached the test target):
added the sibling audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
(cf. `tests/audit_004808_chain_proptest.rs:5`) and made `id_from` a `const fn`
(pedantic `missing_const_for_fn`). No production changes, no API widening.
No local cargo run per lane rules; re-verify via dispatch.
