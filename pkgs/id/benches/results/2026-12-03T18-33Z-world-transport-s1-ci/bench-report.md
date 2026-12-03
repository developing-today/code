## Benchmark regression report (vs committed baselines)

Threshold: a benchmark is flagged when its median is more than 20% above baseline. Baselines were taken on the reference machine in `pkgs/id/benches/BASELINES.md`; shared CI runners differ, so treat flags as a prompt to investigate, not a verdict.

| benchmark | unit | baseline median | current median | change | status |
| --- | --- | ---: | ---: | ---: | --- |
| journal_append_fsync | us_per_append | 5180.353 | — | — | not run |
| checkpoint_compaction | us_per_compact | 10971.985 | — | — | not run |
| guest_replay | us_per_event | 0.170 | — | — | not run |
| session_fanout | us_per_delivery | 1.437 | — | — | not run |
| many_worlds | ms_per_command | 1065.462 | — | — | incomparable (malformed bench line) |
| fuel_spin_isolation | ms_per_command | 2.084 | — | — | incomparable (malformed bench line) |
| fuel_spin_persistent | ms_per_command | 4.593 | — | — | incomparable (malformed bench line) |
| session_roundtrip_join_iroh | us_per_join | — | 1437.000 | — | no baseline |
| session_roundtrip_iroh | us_per_roundtrip | — | 1082.000 | — | no baseline |
| session_roundtrip_join_iroh_relay | us_per_join | — | 2162.000 | — | no baseline |
| session_roundtrip_iroh_relay | us_per_roundtrip | — | 1222.000 | — | no baseline |
| session_roundtrip_join | us_per_join | — | 461.000 | — | no baseline |
| session_roundtrip | us_per_roundtrip | — | 1007.000 | — | no baseline |
| session_roundtrip_join_ssh | us_per_join | — | 598.000 | — | no baseline |
| session_roundtrip_ssh | us_per_roundtrip | — | 1022.000 | — | no baseline |

✅ No benchmark regressed more than 20% against the committed baselines.
⚠️ **3 benchmark(s) had malformed bench lines:** many_worlds (baseline: duplicate bench line), fuel_spin_isolation (baseline: duplicate bench line), fuel_spin_persistent (baseline: duplicate bench line)
Malformed rows carry no percent change and no verdict: the bench line was present but its median was missing or not a number, or the benchmark appeared more than once in one file (#6876). Fix the harness output or the baseline file; never read these rows as results.
## Benchmark matrix report (vs committed baselines)

Identity: (machine_class, workload, interface, configuration, metric, statistic). Baseline machine class: `fleet-laptop`; current machine class: `ci-runner`. Threshold: a cell is flagged when its value is more than 20% above baseline.

| cell (workload/interface/configuration metric/statistic) | unit | baseline | current | change | status |
| --- | --- | ---: | ---: | ---: | --- |
| journal_append_fsync/in_process/standard-default latency/median | us_per_append | 5398.293 | — | — | incomparable (machine class differs) |
| journal_append_fsync/in_process/standard-default latency/min | us_per_append | 5183.470 | — | — | incomparable (machine class differs) |
| checkpoint_compaction/in_process/standard-default latency/median | us_per_compact | 10739.075 | — | — | incomparable (machine class differs) |
| checkpoint_compaction/in_process/standard-default latency/min | us_per_compact | 10460.883 | — | — | incomparable (machine class differs) |
| guest_replay/in_process/standard-default latency/median | us_per_event | 1.284 | — | — | incomparable (machine class differs) |
| guest_replay/in_process/standard-default latency/min | us_per_event | 1.265 | — | — | incomparable (machine class differs) |
| session_fanout/in_process/standard-default latency/median | us_per_delivery | 0.184 | — | — | incomparable (machine class differs) |
| session_fanout/in_process/standard-default latency/min | us_per_delivery | 0.181 | — | — | incomparable (machine class differs) |
| session_roundtrip/iroh/standard-default latency/median | us_per_roundtrip | — | 1082.000 | — | no baseline |
| session_roundtrip/iroh/standard-default latency/min | us_per_roundtrip | — | 631.000 | — | no baseline |
| session_roundtrip/iroh/standard-relay-local latency/median | us_per_roundtrip | — | 1222.000 | — | no baseline |
| session_roundtrip/iroh/standard-relay-local latency/min | us_per_roundtrip | — | 764.000 | — | no baseline |
| session_roundtrip/websocket/standard-default latency/median | us_per_roundtrip | — | 1007.000 | — | no baseline |
| session_roundtrip/websocket/standard-default latency/min | us_per_roundtrip | — | 547.000 | — | no baseline |
| session_roundtrip/ssh-exec/standard-default latency/median | us_per_roundtrip | — | 1022.000 | — | no baseline |
| session_roundtrip/ssh-exec/standard-default latency/min | us_per_roundtrip | — | 619.000 | — | no baseline |

✅ No matrix cell regressed more than 20% against the committed baselines.
⚠️ **8 cell(s) could not be compared:** journal_append_fsync/in_process/standard-default latency/median (machine class differs: fleet-laptop → ci-runner), journal_append_fsync/in_process/standard-default latency/min (machine class differs: fleet-laptop → ci-runner), checkpoint_compaction/in_process/standard-default latency/median (machine class differs: fleet-laptop → ci-runner), checkpoint_compaction/in_process/standard-default latency/min (machine class differs: fleet-laptop → ci-runner), guest_replay/in_process/standard-default latency/median (machine class differs: fleet-laptop → ci-runner), guest_replay/in_process/standard-default latency/min (machine class differs: fleet-laptop → ci-runner), session_fanout/in_process/standard-default latency/median (machine class differs: fleet-laptop → ci-runner), session_fanout/in_process/standard-default latency/min (machine class differs: fleet-laptop → ci-runner)
Incomparable rows carry no percent change and no verdict: a unit or machine-class change means the two values measure different things, and a zero baseline has no meaningful ratio. Re-baseline (see `pkgs/id/benches/BASELINES.md`) to make them comparable again.
