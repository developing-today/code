# Phase 12 exit audit — re-run #6, 2026-12-02

Step A1 of the results-first plan for [#12231](https://github.com/developing-today/code/issues/12231).
This update remeasures row 1 after the bootstrap-profile change in this
slice. Rows 2–9 retain the commands, outputs, and scope notes from the
2026-12-02 07:20Z audit re-run #5; they were not re-executed here.

| # | Exit criterion | State | Command and evidence | Tracking |
|---|---|---|---|---|
| 1 | Empty directory to a joinable world in under five minutes | **Met** | `bash pkgs/id/scripts/five-minute-path.sh --ref agent-next-23-local/12231-row1-cold-build` — Fleet run [46846518306](https://github.com/developing-today/fleet/actions/runs/46846518306), branch head `f8f7a7c41e1`: `clone=8 build=159 serve=0 invite=0 join=1 records=0`; total **168s** against 300s. The argument suite passed before the timed run. The CLI was built with the disposable `bootstrap` profile and the second node joined and read records. |
| 2 | Add a host capability without editing `world.rs` | **Met** | Carried from re-run #5, row 2: provider registry exit proof, 4 passed, 0 failed. See the linked audit below for command and scope. | — |
| 3 | At least three guest languages pass conformance | **Met** | Carried from re-run #5, row 3: Zig, Rust, and Roc guests pass the conformance suite. See the linked audit below for command and output. | — |
| 4 | Upgrade preserves state and rolls back a failed upgrade | **Met** | Carried from re-run #5, row 4: upgrade suite, 8 passed, 0 failed. See the linked audit below for command and output. | — |
| 5 | 1,000 idle worlds with bounded memory per world | **Met** | Carried from re-run #5, row 5: full-size many-worlds benchmark and per-world memory budget evidence. See the linked audit below for command and output. | — |
| 6 | 100 active worlds at 20 events/s with p99 under 50 ms on the reference laptop | **Not met** | Carried from re-run #5, row 6: the reference-laptop profile is **426.224 ms** against 50 ms; the faster fleet-runner result is a different venue. | [#557](https://github.com/developing-today/code/issues/557) |
| 7 | `world.toml` plus module hash reproduces grants, ceilings, profile, schedules, and invites | **Met** | Carried from re-run #5, row 7: `cargo test -p id-caps world_manifest`, 38 passed, 0 failed. See the linked audit below for scope. | — |
| 8 | Typical redraw uses under 10% of a full frame | **Met** | Carried from re-run #5, row 8: `cargo test -p id-core patch`, 9 passed, 0 failed. See the linked audit below for scope. | #805 tracks other binary/compression work outside this exit-table row. |
| 9 | No new file, network, or process access except through a named, ceilinged provider | **Met** | Carried from re-run #5, row 9: provider tests pass and the authority-boundary audit found no bypass. See the linked audit below for probes and scope. | — |

**Tally: 8 met, 1 not met, 0 unmeasured.** Row 1 now meets its time
target. Step A10 must not create `id/v0.12.0` while row 6 remains unmet.

The preceding full audit is
[`2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun`](../2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-20-00Z_phase_id_phase12_exit_audit_rerun.md).
