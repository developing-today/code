# many-worlds tier re-runs with tier-sized ceilings — silent-assembly wall (10x + 100x)

- **Attempted:** 2026-11-29 20:43–21:49 UTC (two runs, same evening, same host class)
- **Target source:** `developing-today/code` `main` at dispatch (`d5589050` lineage; run head `3711691c` in `developing-today-forks/fleet`)
- **Host class:** standard GitHub-hosted Actions runner via the fleet-command venue — **not** the server-class host #13088's design requires. Same qualification as the 2026-11-27 record.
- **Issues:** #15056 (10x, open-worlds ceiling), #16266 (100x, session ceiling). Scope item 1 of both issues — the tier-sized knobs (`ID_BENCH_MW_MAX_OPEN_WORLDS`, PR #15073; `ID_BENCH_MW_MAX_SESSIONS`) — verified landed on main by lane 1437-D before dispatch.

## Run A — 10x tier (#15056)

- **Fleet run:** [46308622482](https://github.com/developing-today-forks/fleet/actions/runs/46308622482), terminal **cancelled** 2026-11-29T21:49:13Z. Verdict collected by lane 2252-I from the full job log (Linux job 141489679962), 2026-11-29.
- **Command:**

```sh
cd pkgs/id && ID_BENCH_MW_IDLE_WORLDS=10000 ID_BENCH_MW_ACTIVE_WORLDS=1000 ID_BENCH_MW_EVENTS_PER_SECOND=20 ID_BENCH_MW_DURATION_SECS=10 ID_BENCH_MW_MAX_OPEN_WORLDS=1100 cargo bench --bench world_bench -- --only many_worlds
```

- **Observed:** bench profile compiled clean (`Finished bench profile in 10m 45s`); bench binary started 21:03:13Z (`Running benches/world_bench.rs`); then **no output at all** — no result line, no 256-ceiling refusal, no error — for 45m 56s, until cancellation (`context canceled`, 21:49:09Z).

## Run B — 100x tier (#16266)

- **Fleet run:** [46308113785](https://github.com/developing-today-forks/fleet/actions/runs/46308113785), terminal **cancelled** 2026-11-29T21:44:09Z. Verdict collected by Felix lane 0640-EL from the full job log, 2026-11-29.
- **Command:**

```sh
cd pkgs/id && ID_BENCH_MW_IDLE_WORLDS=100000 ID_BENCH_MW_ACTIVE_WORLDS=10000 ID_BENCH_MW_EVENTS_PER_SECOND=20 ID_BENCH_MW_DURATION_SECS=10 ID_BENCH_MW_MAX_OPEN_WORLDS=11000 ID_BENCH_MW_MAX_SESSIONS=11000 cargo bench --bench world_bench -- --only many_worlds
```

- **Observed:** bench profile compiled clean (`Finished bench profile in 9m 44s`); bench binary started 20:57:54Z; then **no output at all** — no result line, no 1,024-session-ceiling refusal, no error — for 45m 45s, until cancellation (21:43:39Z).

## The wall

With both tier-sized ceilings raised, neither tier reaches a result line on this host class: the bench goes silent immediately after start and stays silent for ~46 minutes. The logs cannot distinguish silent computation (world assembly with no progress output) from a hang. The prior code-level refusal signatures (256 open-worlds, 1,024 sessions) do **not** appear — absence of evidence, not proof the raised ceilings cleared the lease phase. No latency, throughput, or sustained-set measurement exists from either run.

## Limits-table entry (for #13088)

| Tier                                | Ceilings applied                    | Result on GitHub-hosted class                                                                     |
| ----------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------- |
| 10x (10,000 idle / 1,000 active)    | open-worlds 1,100                   | No result line within 45m 56s of bench start; run cancelled. Wall: silent assembly, unobservable. |
| 100x (100,000 idle / 10,000 active) | open-worlds 11,000; sessions 11,000 | No result line within 45m 45s of bench start; run cancelled. Wall: silent assembly, unobservable. |

## Disposition

- No further identical GitHub-hosted dispatch: three no-conclusion attempts now stand on this host class (2026-11-27 refusal + these two cancellations).
- Next attempt requires one of: (a) the qualified server-class host from #13088, or (b) a tier split / progress-output instrumentation in `world_bench` so a long assembly phase is observable.
- Serve defaults: no completed-run evidence supports changing either default (open-worlds 256, sessions 1,024); both stay operator-set. Recommendations recorded on #15056 and #16266 (lane 2252-I / Felix lane 0640-EL, 2026-11-29).

Record authored by lane 2252-I (bravo SUSTAIN, 2026-11-29) discharging lane 1437-D's recorded wakes on #15056 and #16266.
