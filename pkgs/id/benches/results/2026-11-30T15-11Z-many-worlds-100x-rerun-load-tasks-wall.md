# many-worlds 100x re-run with tier-sized ceilings + progress heartbeat — load-tasks wall

- **Attempted:** 2026-11-30 14:54–15:54 UTC (one run)
- **Target source:** `developing-today/code` `main` at dispatch, `f8fdb9b43888758ab3be50d2e90c935e518fb806` (includes PR #17153, the #17130 iroh-pin fix, and PR #17072, the `PhaseProgress` heartbeat)
- **Host class:** standard GitHub-hosted Actions runner via the fleet-command venue (`developing-today-forks/fleet`) — **not** the server-class host #13088's design requires. Same qualification as the 2026-11-27 and 2026-11-29 records.
- **Issue:** #16266 (100x, session ceiling). Scope item 1 (the `ID_BENCH_MW_MAX_SESSIONS` knob, PR #16279) and the PhaseProgress heartbeat (PR #17072) were both landed on main before dispatch. This run discharges the wake recorded on #16266 after the previous attempt (fleet run 46390151782) failed at compile time on the #17130 iroh split.
- **Fleet run:** [46444090608](https://github.com/developing-today-forks/fleet/actions/runs/46444090608), terminal **cancelled** 2026-11-30T15:54:11Z — the venue's 60-minute job budget expired (job started 14:54:02Z; command step duration 3,401,728 ms; `context canceled`). Verdict collected by Xaltha lane 0900-F from the full job log, 2026-11-30.
- **Command:**

```sh
cd pkgs/id && ID_BENCH_MW_IDLE_WORLDS=100000 ID_BENCH_MW_ACTIVE_WORLDS=10000 ID_BENCH_MW_EVENTS_PER_SECOND=20 ID_BENCH_MW_DURATION_SECS=10 ID_BENCH_MW_MAX_OPEN_WORLDS=11000 ID_BENCH_MW_MAX_SESSIONS=11000 cargo bench --bench world_bench -- --only many_worlds
```

## Observed (from the PhaseProgress heartbeat, stderr)

- Bench profile compiled clean: `Finished bench profile in 13m 56s` (15:11:29Z) — main compiles again after #17153. Bench binary started 15:11:30Z.
- `phase=idle_worlds`: **100,000/100,000 in 173.5s** (15:11:30Z → 15:14:23Z).
- `phase=active_worlds`: **10,000/10,000 in 44.6s** (15:14:24Z → 15:15:08Z). All 10,000 active leases were acquired and held concurrently — **no `server is busy` refusal**. The raised session ceiling (11,000) cleared the lease phase that the 1,024 default blocked in the 2026-11-27 feasibility run; scope item 1 is verified at tier scale.
- `phase=load_tasks`: start line only — `done=0/10000` at 15:15:09Z — and **no completion line and no further heartbeat for 39m 02s**, until the venue cancelled the job at 15:54:11Z. `PhaseProgress::tick` fires only when a whole load task completes (each task drives 200 sequential awaited inputs: 20 events/s × 10 s), so the measured fact is: **zero of the 10,000 load tasks completed in 39 minutes**. The nominal timed load is 10 s per task; per-input acknowledgement progress inside a task is not observable from the heartbeat.
- No `bench`/`profile` result line was emitted. No latency or throughput numbers exist from this run.

## The wall

The 100x tier's assembly is no longer the wall, and neither is the session ceiling: idle and active assembly together finished in ~3.6 minutes. The new measured wall is the **load phase itself**: at 100x on this host class, the per-world load tasks (200 sequentially awaited inputs each, 10,000 worlds concurrently) do not complete — not one finished within 39 minutes, against a nominal 10-second load duration. Whether individual inputs were acked slowly or stalled outright cannot be distinguished from the current instrumentation; the next observability step is a per-input (or per-N-completions) heartbeat inside the load task, or a smaller-tier bisect (e.g. re-run 10x with the heartbeat, which the 2026-11-29 record could not observe either).

## Scope-3 recommendation (serve session default), for #16266

The host sustained a **10,000-concurrent-session set** during active assembly with the ceiling raised to 11,000 — the 1,024 default is a sizing knob, not a host limit at this scale, and admission was never the bottleneck in this run. But there is still no completed timed-load run, so there is no sustained-load evidence to rest a default change on. **Recommendation: the serve session default stays 1,024, operator-set** (unchanged from the 2026-11-29 recommendation); revisit only with a completed server-class run or a completed load phase at tier scale. No production default was changed by this work.

## Limits-table entry (for #13088)

| Tier                                | Ceilings applied                    | Result on GitHub-hosted class                                                                                                                                                                                                                                                        |
| ----------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 100x (100,000 idle / 10,000 active) | open-worlds 11,000; sessions 11,000 | Assembly completes: idle 100,000 in 173.5s, active 10,000 in 44.6s (session ceiling cleared, no Busy refusal). Load phase: 0/10,000 tasks completed in 39m 02s; run cancelled at the venue's 60-min job budget. Wall: load-task completion at 100x, per-input progress unobservable. |
