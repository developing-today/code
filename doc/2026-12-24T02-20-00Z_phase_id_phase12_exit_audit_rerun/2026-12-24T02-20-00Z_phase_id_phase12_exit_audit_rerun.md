# Phase 12 exit audit — re-run #7, 2026-12-24

Step A1 for [#12231](https://github.com/developing-today/code/issues/12231).
This audit incorporates the merged row-1 bootstrap result and row-6
reference-laptop result, plus the latest merged evidence for the other
criteria. No product code changes are part of the audit.

**Measured against:** `developing-today/code` main at
`e7576ac67787931134dbc294c95570e4017032cc` (2026-12-24). Evidence is
listed per row with its command, decisive output, and source commit or
merged record. The targeted current-main test/bench batch is still queued
in Fleet without a run ID; this audit therefore relies on the latest
completed evidence listed below rather than claiming that batch ran.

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

**Tally: 9 met, 0 not met, 0 unmeasured.** The A1 evidence is complete;
the current-main test/bench batch remains an additional queued verification,
not an evidence result.

## A10 release gate

The `id/v0.12.0` tag has not been created. After PR [#29710](https://github.com/developing-today/code/pull/29710)
fixed workflow pagination and synchronized the deploy tool's watched set,
the live gate resolved all ten watched workflows for current main
`e7576ac67787931134dbc294c95570e4017032cc` and refused four red signals:

- `id`: cancelled, run [51474792733](https://github.com/developing-today/code/actions/runs/51474792733), tracked by [#29429](https://github.com/developing-today/code/issues/29429).
- `mcpx`: failed, run [51458128264](https://github.com/developing-today/code/actions/runs/51458128264), tracked by [#29470](https://github.com/developing-today/code/issues/29470).
- `mcpx conformance`: failed, run [51361897994](https://github.com/developing-today/code/actions/runs/51361897994), tracked by [#28540](https://github.com/developing-today/code/issues/28540).
- `mcpx nix build`: failed, run [51361640090](https://github.com/developing-today/code/actions/runs/51361640090), tracked by [#29501](https://github.com/developing-today/code/issues/29501).

The release tool must pass against the exact current `main` head before
tagging. Once the four main-gate signals are green, run `deploy release id
--version 0.12.0`; its annotated tag carries the release attestation and
the repo release-point tag, per the workflow recorded in #11177.
