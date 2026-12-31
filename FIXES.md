
## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.

## Round 33 fix — set fix12b33-id-sync-2 (PR #35995)

Verify-1 run 53022750669: both suites `TEST_RC=101` (compile), `CLIPPY_RC_id-sync=101` on baseline id-grants errors (#35382, untouched; clippy never reached the two new test files). Four E0382 borrow-of-moved-value errors, all test-side: b04 `err_wrong_key` (test :265), `err_len` (:290), `err_no_sig` (:312); b05 `err_sig` (:200).

Root cause: `prop_assert_eq!(err, …)` moves the error, and the following `label()` / `is_policy_rejection()` / `is_identity_failure()` assertions then borrowed it. Neither error type is `Copy`: `SuiteError` derives only `Debug, Clone, PartialEq, Eq` (`pkgs/id/crates/id-sync/src/federation/slices/b04_signature_suites.rs:239-240`), likewise `BindingError` (`pkgs/id/crates/id-sync/src/federation/slices/b05_signer_binding.rs:88-89`). The borrowing accessors are `SuiteError::label` (b04:266) / `is_policy_rejection` (b04:283-288 — only Unknown/Disallowed/Unimplemented are policy, so InvalidSignature and BadSignatureLength correctly assert `!is_policy_rejection()`), and `BindingError::label` (b05:116) / `is_identity_failure` (b05:127-129 — BadSignature is the sole non-identity failure).

Fix (test files only, no production/API change, no assertion weakened or dropped): reorder each affected assertion group so the borrowing checks run first and the moving `prop_assert_eq!` runs last — the same order the suites already use for the unknown/disallowed-suite (b04 test :218-221, :232-237) and unbound/mismatch (b05 test :143-151, :157-166) groups. This also fixes the latent third borrow in each of the `err_wrong_key` / `err_len` / `err_sig` groups (`label()` after the move), which rustc did not reach. Files: `pkgs/id/crates/id-sync/tests/audit_20261231_1713_b04_signature_suites_proptest.rs`, `pkgs/id/crates/id-sync/tests/audit_20261231_1713_b05_signer_binding_proptest.rs`. No local cargo run (remote verification only, per lane rules); clippy own-paths for these files were not reached in verify-1, so any own-path lint would surface in the parent's re-verification.
## Round 33 fix lane B — set fix12b33-id-worlds-2 (PR #35991)

Verify-1 org-run 53022613192: `TEST_RC_id-worlds_world_profile_audit_105238_proptest=101`,
`CLIPPY_RC_id-worlds=101`. Test compile failed with 3× "invalid format string:
expected `}`, found `.`" at `pkgs/id/crates/id-worlds/tests/world_profile_audit_105238_proptest.rs:202,223,243`.
Clippy never reached the id-worlds test target: it stopped in dependency `id-grants`
(lib) on the pre-existing baseline lints (#35382: `redundant_feature_names`,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) — not
fixed here per lane scope.

Root cause (test-side only): `prop_assert!(cond)` with no message stringifies
`cond` into the failure format string, so the struct-variant patterns
`WorldProfileError::RoomMismatch { .. }` / `EpochRegression { .. }` /
`EpochJump { .. }` inject a bare `{` into that format string. The variants are
struct variants in production (`pkgs/id/crates/id-worlds/src/world_profile.rs:29-53`),
and `apply_replica` returns them in the asserted order — room check first
(world_profile.rs:302-307), epoch regression before the snapshot branch
(:314-319), delta epoch jump after the no-snapshot check (:337-344) — so the
oracle was right and only the assertion form was broken. Fix follows the
sibling-test convention (e.g. attachment_dispatch_multi_transport_net_proptest.rs:149):
pass an explicit message, `prop_assert!(matches!(...), "expected RoomMismatch")`
(and EpochRegression / EpochJump likewise). No assertion weakened; the
`code()` / `is_sequence_or_epoch_error()` / `is_asset_cache_error()` checks
(world_profile.rs:71-106) are unchanged.

Pre-emptive own-path clippy hardening in the same file (pedantic+nursery warn,
`-D warnings`, crates/id-worlds/Cargo.toml:180-181; clippy had not reached this
target, so these are unverified-by-log): `default_cadence` → `const fn`
(`missing_const_for_fn`, the lint that fired in id-grants); the four
`assert_eq!("valid tracker", "failed")`-style constant assertions in the two
boundary tests replaced with bind-then-`assert!(res.is_ok(), ...)` +
let-else-return (avoids `assertions_on_constants` without `panic!`/`unwrap`,
both denied at Cargo.toml:183-185); manual max-update in the prefetch oracle
collapsed to `(*entry_max).max(priority)`. No production code changed, no
public API widened. Remaining risk: clippy own-paths for this file are still
unobserved until a verify run gets past the id-grants baseline; test oracles
were re-checked by reading production (apply_replica :300-377, register_asset
:413-445, should_interpolate_step :451-453) but not executed locally per lane rules.
