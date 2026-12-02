# Phase 12 exit audit — re-run #5, 2026-12-02

Step A1 of the results-first plan, re-run for
[#12231](https://github.com/developing-today/code/issues/12231). Scope is
the nine exit criteria in
[`.opencode/plans/phase-12-platform-flexibility.md`](../../.opencode/plans/phase-12-platform-flexibility.md).
This is an audit; it makes no Phase 12 product changes.

## Row 1 measurement

Command dispatched through Fleet to a GitHub-hosted runner:

```text
bash pkgs/id/scripts/five-minute-path.sh
```

Run [46825702656](https://github.com/developing-today/fleet/actions/runs/46825702656)
ran on Ubuntu 24.04 in `us-west-2` on 2026-12-02. The script cloned
`https://github.com/developing-today/code.git` at its default branch, built
the `id` release library variant, started the world, invited a friend,
observed the second node join, and read the world records. Its decisive
output was:

```text
step times (seconds): clone=8 build=559 serve=0 invite=0 join=1 records=0
total elapsed: 568s (budget: 300s)
RESULT verdict=FAIL elapsed_s=568 budget_s=300 world=five-minute steps=clone=8 build=559 serve=0 invite=0 join=1 records=0
```

The runner job is failed because the script exits nonzero when elapsed time
is not under 300 seconds. The end-to-end join completed; the criterion still
fails because the measured path took 568 seconds, with the build alone taking
559 seconds.

## Nine-criterion record

Rows 2–9 carry forward the commands and evidence in the
[2026-12-02 audit re-run #4](../2026-12-02T07-05-00Z_phase_id_phase12_exit_audit_rerun/2026-12-02T07-05-00Z_phase_id_phase12_exit_audit_rerun.md).
Those rows were not re-executed in this pass. This re-run updates row 1
with the later Fleet run recorded above.

| # | Exit criterion | State | Command and observed output | Tracking |
|---|---|---|---|---|
| 1 | Empty directory to a joinable world in under five minutes | **Not met** | `bash pkgs/id/scripts/five-minute-path.sh` — Fleet run #46825702656 completed clone, build, serve, invite, join and records in 568s; budget 300s. | #12231 |
| 2 | Add a host capability without editing `world.rs` | **Met** | `cargo test --manifest-path pkgs/id/Cargo.toml --test provider_registry_exit_proof` — 4 passed, 0 failed; registry probe is catalogued, excluded from the default ceiling, and refused until granted. | — |
| 3 | At least three guest languages pass conformance | **Met** | `cargo test -p id-worlds --all-features sandbox::tests::conformance` — 5 passed, 0 failed across `roc-counter`, `rust-counter`, `zig-counter`, and `tic-tac-toe` modules (Roc, Rust and Zig guests). | — |
| 4 | Upgrade preserves state and rolls back a failed upgrade | **Met** | `cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib upgrade` — 8 passed, 0 failed, including snapshot migration and failed-upgrade rollback. | — |
| 5 | 1,000 idle worlds with bounded memory per world | **Met** | Full-size `many_worlds` benchmark — 1,000 idle worlds materialized, 100 active worlds evicted and reopened, with per-world memory budget/refusal evidence. | #557 memory-budget evidence |
| 6 | 100 active worlds at 20 events/s with p99 under 50 ms | **Met** | Full-size run #46471868967: `cargo bench --bench world_bench --no-run`, then the bench binary with `--only many_worlds`; 1,000 idle / 100 active, 20 events/s, 20,000 commands. `p99_ms=2.018`, `target_p99_ms=50`, `target_met=true`, `completed_events_per_second=1999.9`, `checkpoints=100`, `evicted=100`, `reopened=100`. | — |
| 7 | `world.toml` plus module hash reproduces grants, ceilings, profile, schedules and invites | **Met** | `cargo test -p id-caps world_manifest` — 38 passed, 0 failed, including idempotent apply and drift detection. | — |
| 8 | Typical redraw uses under 10% of a full frame | **Met** | `cargo test -p id-core patch` — 9 passed, 0 failed, including patch/full-frame parity and the under-10% assertion. | #805 tracks the remaining binary/compression work outside this exit-table row |
| 9 | No new file, network or process access except through a named, ceilinged provider | **Met** | `cargo test -p id-caps world_caps` — 42 passed, 0 failed; the end-to-end authority-boundary audit found no bypass, with probe tests recorded green. | — |

**Tally: 8 met, 1 not met, 0 unmeasured.** Row 1 remains the sole unmet
criterion; its latest measured result is 568 seconds against 300 seconds.
Row 6 is met by the full-size run on a GitHub-hosted runner, as recorded in
audit re-run #4. Step A10 must not create `id/v0.12.0` until a later audit
shows nine rows met.

## Evidence limits

Only row 1 was newly measured in this pass. Rows 2–9 retain the evidence
and scope limits stated in the 2026-12-02 audit re-run #4. The five-minute
path script did not print the cloned commit SHA, so this record identifies
its source as the default branch resolved during Fleet run #46825702656.
The row-6 result is a full-size measurement on a 4-vCPU GitHub-hosted
runner, as recorded in audit re-run #4.
