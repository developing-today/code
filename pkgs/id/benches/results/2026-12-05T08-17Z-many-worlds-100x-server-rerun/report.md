# 100x server-class feasibility run (#13088)

## Scope

This refreshed-main run attempted the 100x `many_worlds` workload on the design-defined server-class host and measured the 1M-event single-world frame. It found the first wall in timed load and was stopped after a sustained throughput sample.

## Host and manifest

The run used the registered `amd-6` host through Fleet T1 Commander, with `fleet-build-lock` for the release build. The host reported an AMD Ryzen 7 7840U (16 logical threads), 123 GiB RAM, NixOS 26.11 / Linux 6.18.60, and a Samsung SSD 990 PRO 4 TB NVMe. `/home` had 64 GiB free at start and 49 GiB during the load sample; no disk capacity failure occurred. The committed [run manifest](run-manifest.json) records source SHA `e795d7ef30efcd3ca1a0d571cd5fe24d00cc6e9f`, machine class, workload, and phase results.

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
TMPDIR=/tmp/id-13088-100x-26904-rerun \
nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only many_worlds
```

Results on `e795d7ef30efcd3ca1a0d571cd5fe24d00cc6e9f`:

- Idle-world assembly: 100,000 / 100,000 in 1,194.3 seconds.
- Active-world assembly: 10,000 / 10,000 in 843.7 seconds, with no `Busy` refusal.
- Timed load: 324,570 / 2,000,000 inputs acknowledged in 996.5 seconds (325.7 inputs/s vs 200,000/s offered); 0 / 10,000 load tasks completed.
- `/proc/pressure/io` at 869.4 seconds of load showed `some avg60=43.08%` and `full avg60=39.10%`. Free space was 49 GiB; there was no ENOSPC or OOM event.

The first wall is aggregate timed-load I/O throughput under 10,000 active worlds. The run was deliberately stopped with SIGTERM after the sustained sample; it emitted no completed load-task latency profile. A separate single-append profile and the high I/O PSI support a host-storage saturation reading. This slice did not identify a code limit.

Relevant harness output:

```text
progress many_worlds phase=idle_worlds done=100000/100000 elapsed_secs=1194.3
progress many_worlds phase=active_worlds done=10000/10000 elapsed_secs=843.7
progress many_worlds phase=load_tasks done=0/10000 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=324570/2000000 elapsed_secs=996.5
```

## 1M-event frame profile

On the same source SHA and server-class host, the following command applied one million events in 1.417 seconds:

```sh
cd pkgs/id
ID_BENCH_FRAME_EVENTS=1000000 ID_BENCH_MACHINE_CLASS=server-class \
  nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only frame_cost
```

```text
profile frame_cost guest=territory seats=2 events=1000000 view_fuel=958616 view_wall_us_med=77.4 layout_fuel=958683 layout_calls=5 layout_wall_us_med=77.7 update_fuel_max=59807 applied_secs=1.417
```

## Supporting append profile

A separate release profile on the same source SHA and host used:

```sh
cd pkgs/id
ID_BENCH_MACHINE_CLASS=server-class \
  nix develop --command /home/user/tools/fleet-build-lock -- \
  cargo bench --bench world_bench -- --only journal_append_fsync
```

It produced a 5-rep median of 5,350.552 microseconds per append (minimum 5,164.126 microseconds). Its machine manifest and samples are committed in [fsync-profile.jsonl](fsync-profile.jsonl); this supports the I/O-bound reading.

## Outcome

The requested 100,000 idle / 10,000 active attempt, the first load wall, and the 1M-event frame profile are recorded. The run stopped at the first hard wall as specified; no production behavior changed and no code-limit follow-up was identified.
