# Phase 12 exit audit — re-run #3, 2026-11-29

Step A1 of the 2026-11-21 results-first plan, re-run against `main` at
`3626c04a118d3b44329b0b2529b485ff7d697c42` for
[#12231](https://github.com/developing-today/code/issues/12231). Scope is the
nine exit criteria in `.opencode/plans/phase-12-platform-flexibility.md`.
This is an audit only, with no Phase 12 product fixes. "Met" requires direct
evidence; "not met" records a failed target; "unmeasured" means the available
evidence does not prove the target.

This re-run supersedes the tally of the 2026-11-22 re-run
(`doc/2026-11-22T14-45-14Z_phase_id_phase12_exit_audit_rerun/`, 6 met /
2 not met / 1 unmeasured, itself merged via PR #12598's record set) wherever
the two disagree; the earlier records stand unedited as evidence. Unlike the
2026-11-22 re-run, this pass ran no fresh laptop commands: every verdict
below rests on the GitHub record (issue closures with their recorded runs,
merged PRs, and files read on current main), and each row says so. Rows whose
verdict is unchanged carry the 2026-11-22 record's evidence forward by
reference rather than re-claiming a fresh run.

| # | Exit criterion | State | Evidence | Open tracking issue |
| --- | --- | --- | --- | --- |
| 1 | Empty directory to joinable world in under 5 minutes | **Unmeasured** | The A9 runner now exists and is merged: PR #12750 (merge `f54185c`) landed `pkgs/id/scripts/five-minute-path.sh` (prints elapsed time with a PASS/FAIL verdict against the 300 s budget), its args-contract test, and the README "Five-minute path" section; [#12595](https://github.com/developing-today/code/issues/12595) closed 2026-11-24T00:27Z on that landing. But no timed end-to-end result is recorded anywhere this pass searched — not on #12595 (its last progress note states explicitly "No timed result yet"), not in the README section, and not in `pkgs/id/benches/BASELINES.md`. The runner landing closed the issue; the criterion is a *timed run*, so this row stays unmeasured — the closed-is-not-verified failure mode the 2026-11-22 record flagged for #1065. | [#12231](https://github.com/developing-today/code/issues/12231) (row-1 timed run still owed; #12595 closed on the runner) |
| 2 | Add a host capability without editing `world.rs` | **Met** | Unchanged since the 2026-11-22 re-run: reference-laptop run at `5703ee4f6`, `cargo test --manifest-path pkgs/id/Cargo.toml --test provider_registry_exit_proof` — 4 passed, 0 failed. No later record contradicts it. | — |
| 3 | At least 3 guest languages pass conformance | **Met** | Flipped since the 2026-11-22 re-run (then: not met, no third language). [#12596](https://github.com/developing-today/code/issues/12596) closed 2026-11-24T17:44Z: SDK skeleton #12793, screen+cap helpers #12827, zig-counter example #12837, and the conformance landing PR #14470 (merged `b37b0e7d8c00`) put `zig-counter` into `CONFORMANCE_MODULES` alongside roc-counter, rust-counter and tic-tac-toe. The F12.7 conformance run recorded on #12596 (lane oc-code-02, 2026-11-24T17:39Z): `cargo test -p id-worlds --all-features sandbox::tests::conformance` — 5 passed, 0 failed, each test iterating all 4 modules. | — |
| 4 | Upgrade preserves state and rolls back a failed upgrade | **Met** | Unchanged since the 2026-11-22 re-run: `cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib upgrade` — 8 passed, 0 failed, including `counter_upgrades_across_a_snapshot_format_change` and `failing_upgrade_leaves_the_old_program_running`. | — |
| 5 | 1,000 idle worlds with bounded memory per world | **Met** | Unchanged: the planning record's full-size run (1,000 idle worlds materialized, held non-resident through lazy open/eviction, `evicted=100 reopened=100`) plus the per-world total memory budget with refusal tests (PR #4628, tracked on [#557](https://github.com/developing-today/code/issues/557), whose memory-budget box is ticked). | — |
| 6 | 100 active worlds at 20 events/s with p99 under 50 ms | **Not met** | `pkgs/id/benches/BASELINES.md` read on current main (`3626c04a`): the latest full-size reference-laptop entry is still p99 426.224 ms with `target_met=false` (20,000 commands; 100 active, 1,000 idle) — 8.5× over target, unchanged from the 2026-11-22 re-run. Later bench sections do not decide this row: the ack-mode comparison (sync/batched/async p99 12.055 / 8.220 / 3.178 ms) was recorded on branch `lane/code-i/22182-many-worlds-ack-modes`, not as a full-size reference-laptop run on main, and one later loaded full-size attempt errored out (`ResolveError::TooManyWorlds` at the 256 open-world ceiling; the ceiling itself is [#15056](https://github.com/developing-today/code/issues/15056)). The owed measurement is an unloaded reference-laptop re-run; queue task 25926 for it remains parked because the laptop has not been verifiably idle (last gate re-verified 2026-11-28, lane 1222-J). | [#557](https://github.com/developing-today/code/issues/557) |
| 7 | `world.toml` plus module hash reproduces grants, ceilings, profile, schedules, and invites | **Met** | Unchanged since the 2026-11-22 re-run: `cargo test -p id-caps world_manifest` — 38 passed, 0 failed, including `apply_is_idempotent` and drift detection. Scope note from that record stands: the proof is at the manifest/state level; no separate live-world reproduction run was performed. | — |
| 8 | Typical redraw uses under 10% of a full frame | **Met** | Unchanged since the 2026-11-22 re-run: `cargo test -p id-core patch` — 9 passed, 0 failed, including `patch_for_a_small_change_is_under_a_tenth_of_the_full_frame`. The remainder (binary encoding and compression) sits on [#805](https://github.com/developing-today/code/issues/805), which the exit-table row does not name. | — (remainder on [#805](https://github.com/developing-today/code/issues/805)) |
| 9 | No new file, network, or process access except through a named, ceilinged provider | **Met** | Stands, and its scope note is now discharged: the 2026-11-22 re-run marked this row met on set completeness (kv #12489, blob #12529, http.fetch #12559, notify #12574, each ceilinged) while flagging that the negative claim — no *other* guest-reachable path exists — had never been audited end to end. That audit has since landed: [#12597](https://github.com/developing-today/code/issues/12597) closed 2026-11-23, its audit merged via PR #12773 with verdict "no bypass found" and probe tests spot-run green (recorded on #12231 by agent felix, 2026-11-23T07:18Z). | — |

**Tally: 7 met, 1 not met, 1 unmeasured.** (2026-11-22 re-run: 6 / 2 / 1.
Movements: row 3 not met → met; row 9's scope-note audit discharged; row 1's
runner landed but its timed run is still unrecorded.)

## Release decision

Do not create `id/v0.12.0` yet. A10 requires a re-run showing nine rows met.
Verified this pass: no `id/v*` tag exists on origin (tag ref query returned
none). The blockers are exactly two:

- Row 1 unmeasured — the five-minute path has a merged runner
  (`pkgs/id/scripts/five-minute-path.sh`, PR #12750) but no recorded timed
  result under 300 s. One real run of that script on a build host, with its
  elapsed-time output recorded on #12231, settles the row either way.
- Row 6 not met — reference-laptop p99 is 426.224 ms against the 50 ms
  target ([#557](https://github.com/developing-today/code/issues/557)); the
  settling measurement needs a verifiably idle reference laptop, and the
  performance gap itself (wake-dominated tail) remains open there.

## Evidence limits

This re-run is a records audit, not a measurement run: no command was
executed against a reference laptop or a runner for it, and no number in it
is new. Rows 2, 4, 5, 7 and 8 rest on the 2026-11-22 records' runs, carried
forward because nothing on the GitHub record since contradicts them; rows 1,
3, 6 and 9 rest on closures, merged PRs and files read firsthand on current
main this pass (`BASELINES.md` and the tag ref set via the GitHub API,
2026-11-29). A future re-run that executes the row-1 script and the row-6
harness is the one that can close this audit line.

Recorded by lane 0452-E (agent work loop bravo SUSTAIN, 2026-11-29) as the
A1 re-run slice of #12231. Refs #12231, #557, #12595, #12596, #12597.
