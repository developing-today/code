# 100x server-class feasibility run (#13088)

## Scope

This current-main run attempted the 100x `many_worlds` workload on the design-defined server-class host. It completed the 100,000 idle and 10,000 active world setup, then found the first wall during timed input load. A separate 1M-event frame profile was also collected.

## Host and manifest

The run used the registered `amd-6` host, whose AMD Ryzen 7 7840U has 16 logical threads and 8 cores, with 123 GiB RAM and a Samsung SSD 990 PRO 4 TB NVMe. The host runs NixOS 26.11 / Linux 6.18.60. Free `/home` space was about 52 GiB at run start and 49 GiB at the load wall; there was no OOM or ENOSPC event. The [run manifest](run-manifest.json) records source SHA `f692375c856208f5bcb07378f6e8cc74d35807ff`, machine class, workload, and phase results. The full harness output is in [run.log](run.log).

## 100x `many_worlds` attempt

The release benchmark ran from `pkgs/id` with the tier-sized limits: 100,000 idle worlds, 10,000 active worlds, 20 events/s/world for 10 seconds, and 11,000 open-world and session ceilings.

Results on `f692375c856208f5bcb07378f6e8cc74d35807ff`:

- Idle-world assembly: 100,000 / 100,000 in 1,162.5 seconds.
- Active-world assembly: 10,000 / 10,000 in 824.6 seconds, with no `Busy` refusal.
- Timed load: 345,883 / 2,000,000 inputs acknowledged in 1,008.8 seconds (342.8 inputs/s vs 200,000/s offered); 0 / 10,000 load tasks completed.
- `/proc/pressure/io` at 939.5 seconds of load showed `some avg60=48.95%` and `full avg60=45.16%`. Free space was 49 GiB. The run was deliberately stopped with SIGTERM after the sustained wall; there was no disk-capacity failure.

The first wall is aggregate timed-load input throughput under 10,000 active worlds. The pressure sample and same-host append profile support an I/O-bound host reading. This run did not isolate a code limit, so it does not identify a code-limit follow-up.

Relevant harness output:

```text
progress many_worlds phase=idle_worlds done=100000/100000 elapsed_secs=1162.5
progress many_worlds phase=active_worlds done=10000/10000 elapsed_secs=824.6
progress many_worlds phase=load_tasks done=0/10000 elapsed_secs=0.0
progress many_worlds phase=load_inputs done=345883/2000000 elapsed_secs=1008.8
```

## 1M-event frame profile

On the same source SHA and server-class host, the profile applied one million events in 1.464 seconds:

```text
profile frame_cost guest=territory seats=2 events=1000000 view_fuel=958616 view_wall_us_med=79.5 layout_fuel=958683 layout_calls=5 layout_wall_us_med=79.0 update_fuel_max=59807 applied_secs=1.464
```

## Supporting append profile

A five-repetition `journal_append_fsync` release profile on the same source SHA produced a median of 8,869.773 microseconds per append (minimum 6,259.019 microseconds). Its harness manifest and samples are committed in [fsync-profile.jsonl](fsync-profile.jsonl). I/O pressure remained elevated during this profile, so treat it as supporting context rather than an isolated baseline.

## Outcome

The requested 100,000 idle / 10,000 active attempt and first timed-load wall are recorded with a manifest. The run stopped after a sustained wall; it identified no code-limit follow-up and changed no production behavior.
