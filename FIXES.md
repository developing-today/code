
## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.

## Round 33 fix-forward lane B — set fix12b33-id-sync-3 (PR #35994)

Verify-1 run 53022750522: all three applied suites red (`TEST_RC=101` each), `CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors) before clippy reached id-sync test targets. Test-side fixes only; no production code, no public API change, no local cargo (rustfmt `--check` on the three files: clean).

- **b19** (`gemini_r216_b19_signed_receipt_proptest.rs`): the test ran and failed at line 152, `ledger.record(ret_verified).is_err()`. Oracle error, not a production bug: `ReceiptLedger::record` in `pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs:618-624` documents and implements identical re-record as an idempotent no-op (`Some(held) if held.receipt == receipt.receipt => Ok(())`, :623); only a *different* receipt under a held id is `Err(DuplicateId(id))` (:624). Aligned and strengthened: identical re-record asserts `Ok(())` with len still 1; a conflicting receipt (flipped payload digest, different scope, same `receipt_id_1`, properly signed and verified) asserts exact `Err(ReceiptError::DuplicateId(receipt_id_1))` with len still 1; a distinct `receipt_id_2` receipt then records alongside (len/count 2), exercising the previously only-assumed-distinct second id. Extracted a `verified_retained` helper for the three issue+verify sites. Also dropped `ctx1.clone()` ×2 (`ReceiptContext` is `Copy`, b19_signed_receipt.rs:377 — clippy `clone_on_copy`).
- **b21** (`gemini_r216_b21_result_dedup_proptest.rs`): 3× E0382 borrow-of-moved (`first`, `dup`, `after_evict`) — `prop_assert_eq!` moved each `ShortCircuit` before the predicate assertions. Reordered predicate assertions before the equality assertion in all three cases; no clones added, no assertion weakened. Clippy own-path audit: capacity loop `i as u8` (cast-truncation) replaced with `(0u8..).take(cap)`; two previously unasserted `ResultSet::register` verdicts now assert `Registration::New`; one >100-col line rewrapped.
- **xmod** (`xmod_171726_discovery_client_proptest.rs`): 1× E0382 borrow-of-moved `cfg` — `prop_assert_eq!(cfg.clone(), cfg)` moved `cfg` before the `Debug` format. Now binds `cloned = cfg.clone()` and asserts `&cloned == &cfg`, leaving `cfg` live for the Debug assertions. One >100-col line rewrapped.

Residual risk: clippy could not reach these files in verify-1 (id-grants baseline #35382 blocks the `id-sync --tests` clippy build), so own-path clippy cleanliness is by audit against the crate lint set (pedantic/nursery warn, `-D warnings`), not by a green clippy run; verify-2 test runs are the compile/pass evidence for the three suites.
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
