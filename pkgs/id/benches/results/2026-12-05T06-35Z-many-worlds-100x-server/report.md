# 100x server-class feasibility slice (#13088)

## Scope

This slice records the 100x `many_worlds` attempt and the 1M-event single-world frame profile on the design-defined server-class host. The run found its first wall in timed load, so it was stopped after a sustained throughput sample.

## Host and manifest

The run used the registered `amd-6` host through Fleet T1 Commander, with `fleet-build-lock` for the release build. The host reported an AMD Ryzen 7 7840U (16 logical threads), 123 GiB RAM, NixOS 26.11 / Linux 6.18.60, and a Samsung SSD 990 PRO 4 TB NVMe. `/home` had 65 GiB free at start and 64 GiB at stop. The committed [run manifest](run-manifest.json) records the target SHA, workload, machine class, and phase results.

## 100x `many_worlds` attempt

Command, from `pkgs/id`:

```sh
ID_BENCH_MW_IDLE_WORLDS=100000 \
ID_BENCH_MW_ACTIVE_WORLDS=10000 \
ID_BENCH_MW_EVENTS_PER_SECOND=20 \
ID_BENCH_MW_DURATION_SECS=10 \
ID_BENCH_MW_MAX_OPEN_WORLDS=11000 \
ID_BENCH_MW_MAX_SESSIONS=11000 \
ID_BENCH_MACHINE_CLASS=server-class \
TMPDIR=/tmp/id-13088-100x-26904 \
nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only many_worlds
```

Results:

- Idle-world assembly: 100,000 / 100,000 in 1,283.9 seconds.
- Active-world assembly: 10,000 / 10,000 in 835.5 seconds, with no `Busy` refusal.
- Timed load: 323,777 / 2,000,000 inputs acknowledged in 1,010.7 seconds (320.3 inputs/s vs 200,000/s offered); 0 / 10,000 load tasks completed.
- `/proc/pressure/io` during the load showed `some avg60=45.56%` and `full avg60=41.50%`. Free space remained at 63–66 GiB; there was no ENOSPC or OOM event.

The first wall is aggregate timed-load I/O throughput under 10,000 active worlds. The run was deliberately stopped with SIGTERM after the sustained sample; it emitted no completed load-task latency profile. The separate single-append profile below and the high I/O PSI support a host-storage saturation reading. This slice did not identify a code limit, so it did not file a new production-fix issue.

Relevant harness output:

```text
progress many_worlds phase=idle_worlds done=100000/100000 elapsed_secs=1283.9
progress many_worlds phase=active_worlds done=10000/10000 elapsed_secs=835.5
progress many_worlds phase=load_tasks done=0/10000 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=323777/2000000 elapsed_secs=1010.7
```

## 1M-event frame profile

On the same server-class host, the following command applied one million events in 1.487 seconds:

```sh
cd pkgs/id
ID_BENCH_FRAME_EVENTS=1000000 ID_BENCH_MACHINE_CLASS=server-class \
  nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only frame_cost
```

The profile output was:

```text
profile frame_cost guest=territory seats=2 events=1000000 view_fuel=958616 view_wall_us_med=79.2 layout_fuel=958683 layout_calls=5 layout_wall_us_med=79.8 update_fuel_max=59807 applied_secs=1.487
```

The host and source metadata are in `run-manifest.json`.

## Supporting append profile

A separate release profile on the same host used:

```sh
ID_BENCH_MACHINE_CLASS=server-class \
  nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only journal_append_fsync
```

It produced a 5-rep median of 5,233.568 microseconds per append (minimum 5,135.858 microseconds). Its machine manifest and samples are committed in [fsync-profile.jsonl](fsync-profile.jsonl). This is consistent with the I/O pressure observed during the 100x timed-load wall.

## Smoke check

Before the full attempt, `many_worlds --quick` passed on this host with 10 idle / 4 active worlds and 80 inputs; p99 was 19.278 ms against the 50 ms smoke target. Quick-mode numbers are smoke evidence only and are not used as 100x measurements.

## Outcome

This is a feasibility result, not a pass-at-all-costs run: the requested 100,000 idle / 10,000 active setup and 1M-event frame profile were attempted on a host satisfying the design class; the first hard wall is the timed-load I/O throughput. No code-level limit was demonstrated and no production code was changed. The run record, host manifest, and two measured table entries are the deliverable for #13088.
