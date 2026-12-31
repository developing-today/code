
## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.

## Round 33 fix lane B — set fix12b33-id-worlds-1 (PR #35993)

Verify-1 run 53022750505: all three applied test targets failed to compile (`TEST_RC=101` each); clippy stopped in the id-grants baseline (#35382, untouched) before reaching these files, so own-paths clippy was audited by hand. `world-net-records-budget` was not in the set (git-am merge-up failed) and is untouched. Test-side fixes only; no production or API change, no assertion weakened.

### creator_index_audit_115123_proptest.rs (4 errors)

- `prop_assert!(matches!(res, Err(IndexError::WrongWorld { .. })))` (and the `UnsupportedJournalVersion` / `Malformed { line: 2, .. }` twins): proptest's `prop_assert!` stringifies its condition into a format string, so struct-pattern braces are a compile error ("invalid format string: expected `}`, found `.`"). Bound each `matches!` to a named bool first, then `prop_assert!(bool)` — same exact variant/line assertions. Oracle alignment: duplicate is refused before reading at `crates/id-worlds/src/creator_index.rs:219-221`, wrong-world at `:344-349`, unsupported version (outside `1..=MAX_JOURNAL_VERSION`) at `:350-355`, malformed line (1-based) at `:326-330`; builder-unchanged contract documented at `:206-210` and honoured by inserting only after a successful read at `:252-253`.
- `prop_assert_eq!(world.active_module, expected_active)` moved `Option<String>` out of a shared reference (E0507; `world()` returns `&WorldEntry`, `creator_index.rs:479-481`). Compare references instead: `prop_assert_eq!(&world.active_module, &expected_active)`. The journal oracle itself matches production: torn tail labelled and excluded from `journal_bytes` (`:311-318`), blank lines skipped without counting as entries (`:320-330`), activity is the max issued/revoked time and installs/active module track the last `ProgramInstalled` (`:358-375`); entry JSON shapes match `JournalEntry` (`world/journal.rs:216` Created, `:223` Issued, `:256` Revoked, `:451` Committed) and `WorldEventKind::ProgramInstalled` (`world/mod.rs:421-441`).
- Hardening while here: replaced three `assert_eq!("literal", "literal")` failure hacks in the boundary tests with `unreachable!(...)` (same fail-the-test semantics, no constant-assertion clippy risk), and made the `fresh_or_rebuild` rebuild closure `move` the index instead of cloning it (last use; avoids a redundant-clone warning). Search/order/by-world/from-json oracles re-checked against `creator_index.rs:438-558` (deny-unknown-fields at `:163`, schema-version gate at `:444-452`, name/world/recent-activity orderings at `:503-544`, empty worlds retained by `by_world` at `:546-558`) and `fresh_or_rebuild` at `:591-613` — all aligned, unchanged.

### multi_node_session_router_edge_proptest.rs (2 errors)

- `string_regex(...).unwrap_or_else(|_| Just(...).boxed())`: `string_regex` yields `RegexGeneratorStrategy<String>`, so the fallback `BoxedStrategy<String>` mismatched (E0308 at both strategy helpers). Added `.map(|s| s.boxed())` before `unwrap_or_else`, the same pattern as the landed `world_line_edge_proptest.rs:7-9`. Oracles re-checked against `multi_node_session/router.rs`: blank world id refused (`:187-191`), duplicate registration (`:196-198`), unminted cap → `InvalidJoinCapability` (`:282-286`), disconnect/resume touch only the named link (`:340-408`), cross-world resume token → `CrossWorldCapabilityReuse { presented_for, minted_for }` (`:373-380`), missing link → `LinkNotFound` and carrier update gated by `authorize_write` (`:315-338`; Https tier 2 → IrohQuic tier 3 is an upgrade, `multi_transport.rs:47-54,135-150`) — all aligned, unchanged.

### world_spill_gate_edge_proptest.rs (1 error)

- Same `string_regex`/`BoxedStrategy` mismatch (E0308) in `host_strategy`; same `.map(|s| s.boxed())` fix. Oracles re-checked against `world/spill_gate.rs`: `replay_lag` is the saturating difference and predicates are variant-exact (`:82-108`), unscoped + valid lease allows and `dispatch_spill` sends exactly once while a denial never sends (`:169-200,243-257`), and lease denial covers foreign holder / epoch mismatch / expiry via `WriteLease::check_writer` (`world/mod.rs:1182-1201`) with expiry at `now_ms >= expiry` (`world/mod.rs:1168-1170`) — all aligned, unchanged.

### Risks

- No local cargo run (per lane rules); compile/runtime/clippy proof is the parent's verify dispatch. Residual risk is a masked secondary error the first compile pass did not surface, or a pedantic/nursery clippy warning in these files that the id-grants baseline failure hid; the hand audit covered the known patterns (clones, constant assertions, format strings, wildcard prelude import as in sibling landed tests).
