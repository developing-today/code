# `world_bench` `many_worlds` (1,000 idle / 100 active / 20 ev/s / 10 s / `sync`) — 2026-12-19 B4c

- **Commit:** `e0f3e59ee91dc018ce25c05ebd5c85e7e8764c36` (`world_bench` built unmodified; `id-worlds` untouched)
- **Binary:** `pkgs/id/target/release/build/id/b7509295ff87ab19/out/world_bench-b7509295ff87ab19` (`opt-level = 3, lto = "thin", codegen-units = 1, strip = true`)
- **Host class:** `devbox-4vcpu-overlay` (`4` logical CPUs, `15Gi` RAM, `/` and `/tmp` mounted on `overlay`, **not** `tmpfs`)
- **Related issues:** `#27657`, `#27667`, `#557` (closed `2026-12-03`), `#15056`, `S3.23`
- **Important venue caveat:** Run 1 executed alongside an active `B4b` build (`cargo test --jobs 2 -p id-cli --features dht --lib discovery_wiring`). Run 2 executed with a light background `cargo` process (`PID 3263765`, `5.7% CPU` at start; 1-min loadavg `7.00` decaying from `task-217`). Neither run is a zero-load bare-NVMe reference run.

## Summary Comparison

| Run / Venue                                                            | `p50_ms` | `p95_ms` |   `p99_ms` | `wake_p99_ms` | `input_ack_p99_ms` | `completed/s` | `burn waits/admitted`     | `target_met` (`< 50 ms`) |
| ---------------------------------------------------------------------- | -------: | -------: | ---------: | ------------: | -----------------: | ------------: | ------------------------- | :----------------------: |
| Historical Fleet 4 vCPU (`2026-11-30`, `392cb0616`, run `46471868967`) |    1.170 |    1.903 |      2.018 |         1.724 |              0.435 |       1,999.9 | n/a                       |          `true`          |
| Historical Ref laptop (`2026-12-03`, `3af91617b`, run 1)               |    8.498 |   10.916 |     11.601 |         1.794 |             10.278 |       1,997.9 | n/a                       |          `true`          |
| Historical Ref laptop (`2026-12-03`, `3af91617b`, run 2)               |    8.549 |   11.029 |     11.904 |         1.797 |             10.840 |       1,998.0 | n/a                       |          `true`          |
| **B4c Run 1** (`2026-12-19T14:24Z`, contended w/ `B4b` `id-caps`)      |   16.538 |   30.585 | **58.300** |         9.164 |             45.083 |       1,997.4 | `23,267 / 60,100` (38.7%) |         `false`          |
| **B4c Run 2** (`2026-12-19T14:53Z`, light bg load `5.7% CPU`)          |   19.271 |   36.490 | **49.944** |         9.438 |             47.473 |       1,992.7 | `20,510 / 60,098` (34.1%) | `true` (0.056 ms margin) |

_(All 100 checkpoint, eviction, and reopen assertions passed in both B4c runs: `checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100`.)_

## Bottleneck Diagnosis (read-only code inspection, `id-worlds` untouched)

1. **Double `sync_data` per single command in `Sync` mode:** `crates/id-worlds/src/world/actor/execution.rs:148-149` runs `journal.append(&stamp).and_then(|()| journal.append(&entry))` (two sequential `write_all` + `sync_data` calls per input). `persist_batch()` (`execution.rs:199-215`) is never reached because `world_bench.rs:716-729` runs one sequential task per world (`queue_depth_max=0`). Mean combined append time was **`15.7–16.6 ms`** on overlayfs (`journal_append_mean_us=15718` / `16552`).
2. **Unconditional double JSON encoding:** `execution.rs:180-187` encodes `journal_entry_line(&stamp)` and `journal_entry_line(&entry)` even when no replication subscribers exist, duplicating `serde_json::to_vec` inside `FileJournal::append` (4 JSON serializations per input).
3. **`GuestBurnBudget` auto-sizing on 4 vCPU:** `crates/id-worlds/src/guest_burn.rs:130-132` computes `default_max_concurrent_for(logical_cpus) = (logical_cpus / 8).max(1)` → **`max_concurrent=1`** on this 4-vCPU VM. Over a third of all guest admissions waited (`23,267 / 60,100` = 38.7% in Run 1; `20,510 / 60,098` = 34.1% in Run 2).
4. **Tokio `sleep_until` wake jitter:** `world_bench.rs:721` still uses `tokio::time::sleep_until` rather than the dedicated OS-thread ticker used by `fuel_spin_*`, contributing `wake_p99_ms=9.164` / `9.438` under load (vs `1.724–1.797 ms` when unloaded).
5. **Overlayfs `fdatasync` variance:** `/` and `/tmp` are mounted on `overlay` (not `tmpfs`, not bare NVMe), pushing single-append mean latency far above the `2026-11-30` Fleet runner (`229 us`).

## Verbatim Output — Run 1 (contended, `2026-12-19T14:24:18Z`–`14:24:46Z`)

```text
=== PRE-RUN SNAPSHOT ===
2026-12-19T14:24:18Z
 14:24:18 up  8:57,  0 user,  load average: 7.47, 5.82, 5.93
               total        used        free      shared  buff/cache   available
Mem:            15Gi       2.4Gi       3.0Gi        46Mi        10Gi        13Gi
Swap:          8.0Gi        25Mi       8.0Gi
Filesystem      Size  Used Avail Use% Mounted on
overlay          98G   51G   43G  55% /
overlay          98G   51G   43G  55% /
--- cargo/rustc procs ---
3166814  0.6  1.0       02:18 /opt/rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/bin/cargo test --jobs 2 -p id-cli --features dht --lib discovery_wiring -- --nocapture
(plus rustc child compiling id-caps for /tmp/wt-b4b-proto)
=== MANY_WORLDS FULL 1000/100/20/10/sync ===
progress many_worlds phase=idle_worlds done=0/1000 elapsed_secs=0.0
progress many_worlds phase=idle_worlds done=479/1000 elapsed_secs=5.0
progress many_worlds phase=idle_worlds done=917/1000 elapsed_secs=10.0
progress many_worlds phase=idle_worlds done=1000/1000 elapsed_secs=10.9
progress many_worlds phase=active_worlds done=0/100 elapsed_secs=0.0
progress many_worlds phase=active_worlds done=100/100 elapsed_secs=5.0
progress many_worlds phase=load_tasks done=0/100 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=0/20000 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=9858/20000 elapsed_secs=5.0
progress many_worlds phase=load_tasks done=1/100 elapsed_secs=10.0
progress many_worlds phase=load_inputs done=19976/20000 elapsed_secs=10.0
progress many_worlds phase=load_tasks done=100/100 elapsed_secs=10.0
progress many_worlds phase=load_inputs done=20000/20000 elapsed_secs=10.0
profile many_worlds host_class=devbox-4vcpu-overlay journal_appends=20200 journal_append_mean_us=15718 journal_append_p50_us=50000 journal_append_p95_us=50000 journal_append_p99_us=50000 commands=20400 command_mean_us=16735 command_p50_us=50000 command_p95_us=50000 command_p99_us=50000 queue_depth_max=0 checkpoints_during_load=0 host_active_worlds=100 host_sessions=100 host_durable_appends=20200 host_append_p50_us=50000 host_append_p95_us=50000 host_append_p99_us=50000 host_outbound_queued_bytes=0 host_outbound_delivered_bytes=0 host_outbound_refused_frames=0 host_outbound_sessions=0 max_session_queued_bytes=0 oldest_session_queue_age_ms=0
profile many_worlds_burn max_concurrent=1 in_flight_max=1 admitted=60100 waits=23267 yields=877
bench many_worlds unit=ms_per_command median=16.538 min=7.176 reps=1 journal_ack_mode=sync p50_ms=16.538 p95_ms=30.585 p99_ms=58.300 wake_p50_ms=1.091 wake_p95_ms=2.218 wake_p99_ms=9.164 input_ack_p50_ms=15.400 input_ack_p95_ms=28.390 input_ack_p99_ms=45.083 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.013 completed_events_per_second=1997.4 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100 max_open_worlds=256 max_sessions=1024
=== EXIT=0 ===
2026-12-19T14:24:46Z
```

## Verbatim Output — Run 2 (light background load, `2026-12-19T14:53:25Z`–`14:53:55Z`)

```text
=== PRE-RUN SOLO SNAPSHOT ===
2026-12-19T14:53:25Z
 14:53:25 up  9:26,  0 user,  load average: 7.00, 5.36, 5.16
               total        used        free      shared  buff/cache   available
Mem:            15Gi       2.5Gi       6.3Gi        34Mi       7.4Gi        13Gi
Swap:          8.0Gi        25Mi       8.0Gi
Filesystem      Size  Used Avail Use% Mounted on
overlay          98G   63G   31G  68% /
overlay          98G   63G   31G  68% /
--- cargo/rustc procs ---
3263765  5.7  0.9       00:15 cargo
=== MANY_WORLDS FULL 1000/100/20/10/sync (SOLO RUN 2) ===
progress many_worlds phase=idle_worlds done=0/1000 elapsed_secs=0.0
progress many_worlds phase=idle_worlds done=345/1000 elapsed_secs=5.0
progress many_worlds phase=idle_worlds done=748/1000 elapsed_secs=10.0
progress many_worlds phase=idle_worlds done=1000/1000 elapsed_secs=11.8
progress many_worlds phase=active_worlds done=0/100 elapsed_secs=0.0
progress many_worlds phase=active_worlds done=92/100 elapsed_secs=5.0
progress many_worlds phase=active_worlds done=100/100 elapsed_secs=5.4
progress many_worlds phase=load_tasks done=0/100 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=0/20000 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=9959/20000 elapsed_secs=5.0
progress many_worlds phase=load_tasks done=1/100 elapsed_secs=10.0
progress many_worlds phase=load_inputs done=19968/20000 elapsed_secs=10.0
progress many_worlds phase=load_tasks done=100/100 elapsed_secs=10.0
progress many_worlds phase=load_inputs done=20000/20000 elapsed_secs=10.0
profile many_worlds host_class=devbox-4vcpu-overlay journal_appends=20200 journal_append_mean_us=16552 journal_append_p50_us=50000 journal_append_p95_us=50000 journal_append_p99_us=50000 commands=20400 command_mean_us=19211 command_p50_us=50000 command_p95_us=50000 command_p99_us=50000 queue_depth_max=0 checkpoints_during_load=0 host_active_worlds=100 host_sessions=100 host_durable_appends=20200 host_append_p50_us=50000 host_append_p95_us=50000 host_append_p99_us=50000 host_outbound_queued_bytes=0 host_outbound_delivered_bytes=0 host_outbound_refused_frames=0 host_outbound_sessions=0 max_session_queued_bytes=0 oldest_session_queue_age_ms=0
profile many_worlds_burn max_concurrent=1 in_flight_max=1 admitted=60098 waits=20510 yields=609
bench many_worlds unit=ms_per_command median=19.271 min=8.767 reps=1 journal_ack_mode=sync p50_ms=19.271 p95_ms=36.490 p99_ms=49.944 wake_p50_ms=1.189 wake_p95_ms=4.113 wake_p99_ms=9.438 input_ack_p50_ms=17.792 input_ack_p95_ms=33.768 input_ack_p99_ms=47.473 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.036 completed_events_per_second=1992.7 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100 max_open_worlds=256 max_sessions=1024
=== EXIT=0 ===
2026-12-19T14:53:55Z
```

## Quick Sub-Benches (`graph_query_fanout`, `blob_gc_partition`, `--quick`)

```text
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=point profile=initial max_steps=1000000 queries=8 fixture_ms=6 p50_ms=0.003 p90_ms=0.034 p99_ms=0.034 steps_p50=8 steps_max=8 page_rows_p50=8 page_rows_max=8 refused=0 refused_at_steps=0 oracle_ok=0 oracle_checked=0 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=point profile=unbounded max_steps=none queries=8 fixture_ms=6 p50_ms=0.003 p90_ms=0.006 p99_ms=0.006 steps_p50=8 steps_max=8 page_rows_p50=8 page_rows_max=8 refused=0 refused_at_steps=0 oracle_ok=8 oracle_checked=8 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=neighbourhood_2 profile=initial max_steps=1000000 queries=8 fixture_ms=6 p50_ms=0.041 p90_ms=0.095 p99_ms=0.095 steps_p50=72 steps_max=72 page_rows_p50=64 page_rows_max=64 refused=0 refused_at_steps=0 oracle_ok=0 oracle_checked=0 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=neighbourhood_2 profile=unbounded max_steps=none queries=8 fixture_ms=6 p50_ms=0.035 p90_ms=0.992 p99_ms=0.992 steps_p50=72 steps_max=72 page_rows_p50=64 page_rows_max=64 refused=0 refused_at_steps=0 oracle_ok=8 oracle_checked=8 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=path profile=initial max_steps=1000000 queries=8 fixture_ms=6 p50_ms=0.019 p90_ms=0.037 p99_ms=0.037 steps_p50=56 steps_max=56 page_rows_p50=8 page_rows_max=8 refused=0 refused_at_steps=0 oracle_ok=0 oracle_checked=0 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=path profile=unbounded max_steps=none queries=8 fixture_ms=6 p50_ms=0.017 p90_ms=0.022 p99_ms=0.022 steps_p50=56 steps_max=56 page_rows_p50=8 page_rows_max=8 refused=0 refused_at_steps=0 oracle_ok=8 oracle_checked=8 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=hot_backlinks profile=initial max_steps=1000000 queries=8 fixture_ms=6 p50_ms=0.041 p90_ms=0.075 p99_ms=0.075 steps_p50=101 steps_max=101 page_rows_p50=100 page_rows_max=100 refused=0 refused_at_steps=0 oracle_ok=0 oracle_checked=0 subscriptions=unsupported requested=8 attained=8
profile graph_query_fanout assertions=2000 nodes=250 hot_in_degree=328 shape=hot_backlinks profile=unbounded max_steps=none queries=8 fixture_ms=6 p50_ms=0.035 p90_ms=0.051 p99_ms=0.051 steps_p50=101 steps_max=101 page_rows_p50=100 page_rows_max=100 refused=0 refused_at_steps=0 oracle_ok=8 oracle_checked=8 subscriptions=unsupported requested=8 attained=8
profile blob_gc_partition blobs=512 total_gib=0.51 handoffs=26 partition_ticks=200 gc_every=20 grace_pct=50 grace_ticks=100 ticks=463 lost=23 handoff_rescued=3 late_refused=52 resurrected=6 garbage_left=0 views_equal=true inventory_equal=true convergence_rounds=1 repair_gib=0.11 plan_passes=69 plan_p50_ms=0.496 plan_p99_ms=1.686 step_total_ms=11.5 sim_ms=61 safe=no
profile blob_gc_partition blobs=512 total_gib=0.51 handoffs=26 partition_ticks=200 gc_every=20 grace_pct=100 grace_ticks=200 ticks=563 lost=0 handoff_rescued=26 late_refused=52 resurrected=52 garbage_left=0 views_equal=true inventory_equal=true convergence_rounds=1 repair_gib=0.13 plan_passes=84 plan_p50_ms=0.532 plan_p99_ms=1.677 step_total_ms=15.3 sim_ms=76 safe=yes
```
