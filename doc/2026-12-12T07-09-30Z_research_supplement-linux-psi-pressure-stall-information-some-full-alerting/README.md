# Track G Supplement (G64-G66): Linux PSI (Pressure Stall Information) -- some/full Metrics & Thrashing Alerts

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, SRE & Incident Response) -- `G64`, `G65`, `G66`
- **Created**: 2026-12-12T07:09:30Z

## 1. Scope & Motivation

Classic utilization gauges (CPU %, free RAM, disk IOPS) cannot tell whether a
host at 85% utilization is running efficiently or actively thrashing and stalling
application threads. Linux Pressure Stall Information (PSI) quantifies the exact
fraction of wall-clock time tasks spend stalled waiting for CPU, memory, or I/O,
enabling accurate right-sizing, early congestion alerts, and proactive load
shedding before OOM kills occur.

## 2. `/proc/pressure/{cpu,memory,io}` & `some` vs. `full` (`G64`)

PSI exports per-resource pressure both system-wide (`/proc/pressure/{cpu,memory,io}`)
and per cgroup v2 (`{cpu,memory,io}.pressure`):

```
some avg10=0.00 avg60=0.00 avg300=0.00 total=0
full avg10=0.00 avg60=0.00 avg300=0.00 total=0
```

| Line       | Definition                                                                  | Operational Meaning                                                                                                                |
| ---------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| **`some`** | % of time at least one runnable task is stalled waiting for the resource    | Early latency impact; other tasks may still make productive CPU progress                                                           |
| **`full`** | % of time **all** non-idle tasks are stalled simultaneously on the resource | Pure wasted CPU cycles / **thrashing** (memory refault storms or saturated I/O queue); severe tail-latency and throughput collapse |

`avg10`, `avg60`, and `avg300` are 10s, 60s, and 300s moving averages (0-100%),
and `total` is cumulative stall time in microseconds for computing exact
Prometheus `rate()` deltas over arbitrary scrape intervals.

Primary references:

- Linux Kernel Documentation -- PSI (Pressure Stall Information): https://docs.kernel.org/accounting/psi.html

## 3. Threshold Selection & Proactive Load Shedding (`G65`)

- **Distinguish Productive Utilization from Thrashing**: A container using 95%
  of its memory limit with `memory.pressure` `full avg60 = 0.00` is healthy (well-
  utilized page cache), whereas a container at 70% RSS with rising `memory`
  `full avg10 > 10%` is actively thrashing and degrading request latency.
- **Realtime Intervention**: Because PSI updates in real time (and supports
  kernel poll triggers), supervisors can shed load, pause low-priority batch
  jobs, or trigger graceful restarts well before a hard OOM kill.

## 4. Observability Guidelines for ID (`G66`)

1. **Alert on PSI `total` Rate / `full` Averages Instead of Raw Memory %**:
   Page on sustained `memory` or `io` `full` pressure (indicating active
   thrashing) rather than static high-RAM-usage thresholds that produce noisy
   false positives on page-cache-heavy workloads.
2. **Collect Per-Cgroup PSI Alongside Host PSI**: Export cgroup v2
   `{cpu,memory,io}.pressure` counters via node/cAdvisor exporters so operators
   can pinpoint which specific container is suffering reclaim or I/O stalls.
3. **Use `some` Pressure for Autoscaling & Capacity Planning**: Rising `cpu`
   `some` pressure signals runnable-queue contention even when average CPU
   utilization looks moderate across bursty intervals.
   | Line | Definition | Operational Meaning |
   | --- | --- | --- |
   | **`some`** | % of time at least one runnable task is stalled waiting for the resource | Early latency impact; other tasks may still make productive CPU progress |
