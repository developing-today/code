# Phase 12 exit audit — re-run #8, 2026-12-26

Step A1 for [#12231](https://github.com/developing-today/code/issues/12231).
This is a dated evidence reconciliation after the merged ID fixes.
It carries forward the row-specific, merged evidence from [A1 re-run #7](../2026-12-24T02-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-24T02-20-00Z_phase_id_phase12_exit_audit_rerun.md)
and updates the current-main gate state. No product code changes are part of
the audit.

**Measured against:** current `developing-today/code` main at
`82c88c854be075849f2316f54548a7f7ee577c2a` (2026-12-26, gate snapshot refreshed 07:48 UTC). The row-specific commands, outputs, and source records
below are carried forward from the merged A1 evidence; this reconciliation
does not claim those commands or the reference-laptop benchmarks were
freshly run at this head. Official ID run [51913754736](https://github.com/developing-today/code/actions/runs/51913754736) is active on ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`; run [51913969327](https://github.com/developing-today/code/actions/runs/51913969327) is queued on that same ancestor. Neither is terminal evidence.

| #   | Exit criterion                                                                             | State   | Command and decisive output                                                                                                                                                                                                                      | Evidence                                                                                                                                                                                               |
| --- | ------------------------------------------------------------------------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Empty directory to a joinable world in under five minutes                                  | **Met** | `bash pkgs/id/scripts/five-minute-path.sh --ref agent-next-23-local/12231-row1-cold-build` → `clone=8 build=159 serve=0 invite=0 join=1 records=0`; **168s**, `RESULT verdict=PASS` against 300s.                                                | Fleet run [46846518306](https://github.com/developing-today/fleet/actions/runs/46846518306), merged PR [#18345](https://github.com/developing-today/code/pull/18345).                                  |
| 2   | Add a host capability without editing `world.rs`                                           | **Met** | `cargo test --test provider_registry_exit_proof` → **4 passed, 0 failed**. The probe is catalogued and refused until explicitly ceilinged; the compile gate recognizes it without a `world.rs` edit.                                             | Phase 12 audit [re-run #5](../2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun.md), test `pkgs/id/tests/provider_registry_exit_proof.rs`. |
| 3   | At least three guest languages pass conformance                                            | **Met** | `cargo test -p id-worlds --lib --features sandbox conformance` → **5 passed, 0 failed**. Roc, Rust, and Zig guest modules are listed in the conformance set.                                                                                     | Zig conformance merged in PR [#14470](https://github.com/developing-today/code/pull/14470); 5/5 result recorded on #12596.                                                                             |
| 4   | Upgrade preserves state and rolls back a failed upgrade                                    | **Met** | `cargo test -p id-worlds --lib upgrade` → **8 passed, 0 failed**, including state preservation and rollback after a deliberately failing upgrade.                                                                                                | Phase 12 audit [re-run #5](../2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun.md).                                                       |
| 5   | 1,000 idle worlds with bounded memory per world                                            | **Met** | `cargo bench --bench world_bench -- --only many_worlds` → 1,000 idle, 100 active, 20 events/s, 20,000 inputs; both reference runs completed 100 checkpoints, evictions, and reopens. Per-world total memory budget and refusal tests are merged. | Two full-size runs recorded in PR [#18809](https://github.com/developing-today/code/pull/18809) and `pkgs/id/benches/BASELINES.md`.                                                                    |
| 6   | 100 active worlds at 20 events/s with p99 under 50 ms on the reference laptop              | **Met** | Same benchmark on the reference laptop → `p99_ms=11.601 target_p99_ms=50 target_met=true`; second run `p99_ms=11.904 target_met=true`. Both completed all 20,000 inputs and passed 100 checkpoint, eviction, and reopen assertions.              | PR [#18809](https://github.com/developing-today/code/pull/18809), merged 2026-12-03; #557 closed on this evidence.                                                                                     |
| 7   | `world.toml` plus module hash reproduces grants, ceilings, profile, schedules, and invites | **Met** | `cargo test -p id-caps world_manifest` → **38 passed, 0 failed**; `cargo test -p id-caps world_caps` → **42 passed, 0 failed**.                                                                                                                  | Phase 12 audit [re-run #5](../2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun.md).                                                       |
| 8   | Typical redraw uses under 10% of a full frame                                              | **Met** | `cargo test -p id-core patch` → **9 passed, 0 failed**, including `patch_for_a_small_change_is_under_a_tenth_of_the_full_frame`.                                                                                                                 | Phase 12 audit [re-run #5](../2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun.md).                                                       |
| 9   | No new file, network, or process access except through a named, ceilinged provider         | **Met** | `cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib authority_boundary` → **4 passed, 0 failed**; the boundary audit enumerated 35 registry entries and found no bypass.                                                           | Authority-boundary audit [PR #12773](https://github.com/developing-today/code/pull/12773), merged 2026-11-23.                                                                                          |

**Tally: 9 met, 0 not met, 0 unmeasured,** carried forward from the
completed row-specific evidence cited per criterion. This evidence
reconciliation does not claim new row-1 or row-6 reference-machine
measurements.

## A10 release gate

The `id/v0.12.0` tag has not been created.

- Audit base: current main `82c88c854be075849f2316f54548a7f7ee577c2a`. The latest completed official `id` workflow run [51870231431](https://github.com/developing-today/code/actions/runs/51870231431) failed on older ancestor `bd2a53fd96d62a13c66b843e49313cacf61366f4`. Runs [51913754736](https://github.com/developing-today/code/actions/runs/51913754736) and [51913969327](https://github.com/developing-today/code/actions/runs/51913969327) are active/queued on older ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`; neither is terminal evidence.
- No `mcpx` push run exists on this audit base. The previous push [51914126797](https://github.com/developing-today/code/actions/runs/51914126797) is active on older head `fae4e42463a3e61934c0082f1be2d39a74e65eb5`. The audit path matches `.github/workflows/mcpx.yml` path filters, so merging this dated record should trigger an exact-head push run on the merge commit.
- After the ID and MCPX signals reach successful terminal states and the full
  gate passes on the exact current main head, run `deploy release id --version
0.12.0`; its annotated tag carries the release attestation and repo
  release-point tag per the workflow recorded in #11177.

---

## 2026-12-26T07-35-54Z Update: Current-main release gate

Current main advanced to `2a51504a64d24fffc6778aa1c094f02389b5ee94`. The official ID workflow run
[51913969327](https://github.com/developing-today/code/actions/runs/51913969327)
is still pending on ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`;
no exact-head `mcpx` push run exists on this current head. The tag remains
absent. This update changes the gate snapshot only; it does not claim the
pending ID run as evidence or change the 9/9 row findings above.

---

## 2026-12-26T07-38-51Z Update: Current main advanced

Current main is now `2a51504a64d24fffc6778aa1c094f02389b5ee94`. The official ID workflow run
[51913969327](https://github.com/developing-today/code/actions/runs/51913969327)
remains pending on ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`.
The prior exact-head MCPX run
[51914126797](https://github.com/developing-today/code/actions/runs/51914126797)
is still in progress on older head `fae4e42463a3e61934c0082f1be2d39a74e65eb5`; no MCPX push run exists on this current head. The tag remains absent.
This update changes only the gate snapshot, not the 9/9 A1 evidence above.

---

## 2026-12-26T07-44-23Z Update: Current-main release gate

Current main is now `aaade59557eb29ba4a56f190ffcf06986669364a`. The official ID workflow run
[51913969327](https://github.com/developing-today/code/actions/runs/51913969327)
remains pending on ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`; run
[51913754736](https://github.com/developing-today/code/actions/runs/51913754736)
is queued on the same ancestor. Neither is terminal evidence. The previous
MCPX run [51914126797](https://github.com/developing-today/code/actions/runs/51914126797)
is still active on older head `fae4e42463a3e61934c0082f1be2d39a74e65eb5`;
there is no MCPX push run on this current head. The tag remains absent. This
update changes the gate snapshot only; it does not change the 9/9 A1 row
findings above.

---

## 2026-12-26T07-48Z Update: Current-main release gate

Current main is `82c88c854be075849f2316f54548a7f7ee577c2a`. Official ID run [51913754736](https://github.com/developing-today/code/actions/runs/51913754736) has its full flake check active on older ancestor `6721efac48746b06a19f2e630942e3cd6e1a7103`; run [51913969327](https://github.com/developing-today/code/actions/runs/51913969327) is queued on that ancestor. The MCPX push [51914126797](https://github.com/developing-today/code/actions/runs/51914126797) is active on older head `fae4e42463a3e61934c0082f1be2d39a74e65eb5`. The tag remains absent. This is a gate snapshot only; it does not change the 9/9 A1 row findings above.
